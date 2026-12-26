//! Aligned text: what is drawn, clicks, the selection, handles and what screen readers
//! are told have to agree about where every character is.

use accesskit::{Action, ActionData};
use accesskit_consumer::{NodeRef, Tree};
use liquid_rust::*;

#[derive(Default)]
struct S {
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Field,
    Editor,
    Selectable,
}
const LATIN: &str = "The quick brown fox jumps over the lazy dog and runs";
const HEBREW: &str = "שלום עולם זה טקסט ארוך יותר משורה אחת ועוד קצת";
const ALIGN: [TextAlign; 4] = [TextAlign::Start, TextAlign::Center, TextAlign::End, TextAlign::Justify];

fn show(kind: Kind, value: &str, align: TextAlign, direction: LayoutDirection) -> Harness<S> {
    let mut h = Harness::with_size(S { text: value.into() }, 300.0, 260.0, move |s: &S, _: &ViewCx| {
        let v = match kind {
            Kind::Field => text_field(bind!(s.text)).text_align(align).label("text").el(),
            Kind::Editor => text_editor(bind!(s.text)).text_align(align).label("text").height(160.0).el(),
            Kind::Selectable => text(s.text.clone()).text_align(align).selectable().width(200.0).el(),
        };
        column((v,)).items(Align::Stretch).padding(Insets { left: 30.0, top: 40.0, right: 50.0, bottom: 20.0 })
    })
    .scale(2.0);
    h.settings(Settings { direction: Some(direction), ..Default::default() });
    h.settle();
    h
}
/// The label of the text, which is itself if it is not a field.
fn label(h: &Harness<S>) -> String {
    if h.exists("text") { "text".into() } else { h.state.text.clone() }
}
fn read<R>(h: &Harness<S>, f: impl FnOnce(NodeRef) -> R) -> R {
    let tree = Tree::new(h.access_tree(), true);
    let node = tree.state().node_by_tree_local_id(h.get(&label(h)).id, accesskit::TreeId::ROOT).unwrap();
    f(node)
}
fn to_rect(b: &accesskit::Rect) -> Rect {
    rect(b.x0 as f32 / 2.0, b.y0 as f32 / 2.0, b.width() as f32 / 2.0, b.height() as f32 / 2.0)
}
/// Where screen readers are told that each character is.
fn characters(h: &Harness<S>) -> Vec<Rect> {
    read(h, |n| {
        let len = n.document_range().text().chars().count();
        let at = |i| n.text_position_from_global_usv_index(i).unwrap();
        let one = |i| {
            let mut r = at(i).to_degenerate_range();
            r.set_end(at(i + 1));
            r.bounding_boxes().first().map_or(Rect::ZERO, to_rect)
        };
        (0..len).map(one).collect()
    })
}
fn try_selection(h: &Harness<S>) -> Option<(usize, usize, Vec<Rect>)> {
    read(h, |n| {
        let s = n.text_selection()?;
        let boxes = s.bounding_boxes().iter().map(to_rect).collect();
        Some((s.start().to_global_usv_index(), s.end().to_global_usv_index(), boxes))
    })
}
fn selection(h: &Harness<S>) -> (usize, usize, Vec<Rect>) {
    try_selection(h).expect("something is selected")
}
fn select(h: &mut Harness<S>, anchor: usize, focus: usize) {
    let label = label(h);
    let s = read(h, |n| {
        let at = |i| n.text_position_from_global_usv_index(i).unwrap().to_raw();
        accesskit::TextSelection { anchor: at(anchor), focus: at(focus) }
    });
    h.access(&label, Action::SetTextSelection, Some(ActionData::SetTextSelection(s)));
    h.settle();
}
/// The first and last column between two heights where `is` finds a pixel.
fn columns(p: &Pixels, x: (f32, f32), y: (f32, f32), is: impl Fn([u8; 4]) -> bool) -> Option<(f32, f32)> {
    let row = |y: u32| ((x.0 * 2.0) as u32..(x.1 * 2.0) as u32).map(move |x| (x, y));
    let mut found = ((y.0 * 2.0).ceil() as u32..(y.1 * 2.0) as u32).flat_map(row).filter_map(|(x, y)| {
        let i = (y * p.width + x) as usize * 4;
        is([p.data[i], p.data[i + 1], p.data[i + 2], p.data[i + 3]]).then_some(x)
    });
    let first = found.next()?;
    let (a, b) = found.fold((first, first), |(a, b), x| (a.min(x), b.max(x)));
    Some((a as f32 / 2.0, (b + 1) as f32 / 2.0))
}
fn everything(mut f: impl FnMut(Kind, &str, TextAlign, LayoutDirection, &str)) {
    for direction in [LayoutDirection::LeftToRight, LayoutDirection::RightToLeft] {
        for kind in [Kind::Field, Kind::Editor, Kind::Selectable] {
            for align in ALIGN {
                for text in [LATIN, HEBREW] {
                    let n = if kind == Kind::Field { text.char_indices().nth(15).unwrap().0 } else { text.len() };
                    let text = text[..n].trim_end();
                    f(kind, text, align, direction, &format!("{kind:?} {align:?} {direction:?} {text}"));
                }
            }
        }
    }
}

#[test]
fn screen_readers_and_clicks_find_characters_where_they_are_drawn() {
    everything(|kind, text, align, direction, name| {
        let mut h = show(kind, text, align, direction);
        let all = characters(&h);
        let pixels = h.render();
        let mut tops: Vec<(f32, f32)> = all.iter().map(|r| (r.y, r.bottom())).collect();
        tops.dedup();
        assert_eq!(tops.len() > 1, kind != Kind::Field, "{name}");
        let own = h.get(&label(&h)).rect;
        let mut seen = Vec::new();
        for y in &tops {
            let space = |i: usize| text.chars().nth(i) == Some(' ');
            let line: Vec<Rect> = (0..all.len()).filter(|i| all[*i].y == y.0 && !space(*i)).map(|i| all[i]).collect();
            let from = line.iter().map(|r| r.x).fold(f32::MAX, f32::min);
            let to = line.iter().map(|r| r.right()).fold(f32::MIN, f32::max);
            let ink = columns(&pixels, (0.0, 300.0), *y, |p| p[..3].iter().all(|c| *c < 110)).unwrap();
            assert!((ink.0 - from).abs() < 2.5 && (ink.1 - to).abs() < 2.5, "{name}: {ink:?} drawn, {from} {to} told");
            assert!(ink.0 >= own.x - 0.5 && ink.1 <= own.right() + 0.5, "{name}: {ink:?} {own:?}");
            seen.push((from - own.x, own.right() - to));
        }
        // And that is where the alignment wants it.
        let rtl = if kind == Kind::Selectable { direction.is_rtl() } else { text == HEBREW || text.starts_with('ש') };
        for (i, (left, right)) in seen.iter().enumerate() {
            let pad = if kind == Kind::Selectable { 0.0 } else { 12.0 };
            let (start, end) = if rtl { (*right, *left) } else { (*left, *right) };
            let fits = match align {
                TextAlign::Center => (start - end).abs() < 1.5,
                TextAlign::End => (end - pad).abs() < 3.0,
                TextAlign::Justify if i + 1 < seen.len() => (start - pad).abs() < 3.0 && (end - pad).abs() < 3.0,
                _ => (start - pad).abs() < 3.0,
            };
            // Text in a field starts at the interface's side.
            assert!(fits || kind == Kind::Field, "{name}: line {i} has {left} and {right} free of {own:?}");
        }
        // A click on either half of a character goes to the nearer side of it.
        for (i, c) in all.iter().enumerate().step_by(3) {
            for (k, before) in [(0.2, text.starts_with('T')), (0.8, !text.starts_with('T'))] {
                let (p, want) = (pt(c.x + c.w * k, c.center().y), if before { i } else { i + 1 });
                if !own.contains(p) {
                    // A space that hangs over the end of its line.
                    assert_eq!(text.chars().nth(i), Some(' '), "{name}");
                    continue;
                }
                if kind == Kind::Selectable {
                    // Has no caret, but the start of a selection says the same.
                    let last = all[all.len() - 1];
                    h.run(1.0);
                    h.drag(p, pt(if text == LATIN { last.right() + 3.0 } else { last.x - 3.0 }, last.center().y));
                    if want < all.len() {
                        let found = try_selection(&h).map(|s| s.0..s.1);
                        assert_eq!(found, Some(want..all.len()), "{name}: character {i} at {k}");
                    }
                    continue;
                }
                h.click(p);
                let (a, b, _) = selection(&h);
                assert_eq!((a, b), (want, want), "{name}: character {i} at {k}");
                let caret = h.ime_area().unwrap().center().x;
                let edge = if k < 0.5 { c.x } else { c.right() };
                // Spaces at the end of a line hang over, the caret does not.
                let pad = if kind == Kind::Editor { 12.0 } else { 0.0 };
                let edge = edge.clamp(own.x + pad, own.right() - pad);
                assert!((caret - edge).abs() < 2.0, "{name}: caret at {caret}, character at {edge}");
            }
        }
    });
}

#[test]
fn the_selection_and_its_handles_are_where_the_characters_are() {
    everything(|kind, text, align, direction, name| {
        let mut h = show(kind, text, align, direction);
        let plain = h.render();
        let all = characters(&h);
        // A word inside of a line.
        let n = text.chars().count();
        let (a, b) = if text.starts_with('T') { (4, 9) } else { (5, 9) };
        assert!(b < n);
        h.click(all[a].center());
        select(&mut h, a, b);
        let (_, _, boxes) = selection(&h);
        assert_eq!(boxes.len(), 1, "{name}");
        let (r, y) = (boxes[0], (boxes[0].y, boxes[0].bottom()));
        let from = all[a..b].iter().map(|r| r.x).fold(f32::MAX, f32::min);
        let to = all[a..b].iter().map(|r| r.right()).fold(f32::MIN, f32::max);
        assert!((r.x - from).abs() < 0.6 && (r.right() - to).abs() < 0.6, "{name}: {r:?} {from} {to}");
        // Blue where it was grey before. The focus ring is blue as well.
        let own = h.get(&label(&h)).rect;
        let x = if kind == Kind::Selectable { (0.0, 300.0) } else { (own.x + 5.0, own.right() - 5.0) };
        let blue = |p: [u8; 4]| p[2] as i32 - p[0] as i32 > 25;
        assert_eq!(columns(&plain, x, y, blue), None, "{name}");
        let without = h.render();
        let drawn = columns(&without, x, (y.0 + 4.0, y.1 - 4.0), blue).unwrap();
        assert!((drawn.0 - from).abs() < 1.5 && (drawn.1 - to).abs() < 1.5, "{name}: {drawn:?} {from} {to}");

        // A long press finds the same word, and its handles stand at its ends.
        let mut h = show(kind, text, align, direction);
        let at = all[(a + b) / 2].center();
        let mut touch = |phase, pos| {
            h.input(Input::Touch { id: 1, phase, pos });
            h.frame();
        };
        touch(TouchPhase::Down, at);
        h.run(0.7);
        h.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: at });
        h.run(0.3);
        h.key(NamedKey::Escape);
        h.settle();
        assert_eq!(selection(&h).0..selection(&h).1, a..b, "{name}");
        let solid = |p: [u8; 4]| p[2] as i32 - p[0] as i32 > 200;
        let mut image = h.render();
        // The ring around a field is just as blue, but it was there before the handles.
        for (now, before) in image.data.chunks_exact_mut(4).zip(without.data.chunks_exact(4)) {
            if solid([before[0], before[1], before[2], before[3]]) {
                now.fill(0);
            }
        }
        let knobs =
            [(r.y - 8.0, r.y - 2.0), (r.bottom() + 2.0, r.bottom() + 8.0)].map(|y| columns(&image, x, y, solid));
        let ends = if text.starts_with('T') { [from, to] } else { [to, from] };
        for (knob, end) in knobs.iter().zip(ends) {
            let k = knob.unwrap_or_else(|| panic!("{name}: no handle at {end}"));
            assert!(((k.0 + k.1) / 2.0 - end).abs() < 2.0, "{name}: handle {k:?} is not at {end}");
        }
        // Pulling the end handle to another character takes the selection there.
        let (last, k) = (&all[b + 1], if text.starts_with('T') { 0.9 } else { 0.1 });
        if (last.y - r.y).abs() > 0.5 {
            return;
        }
        let from = pt(ends[1], r.bottom() + 5.0);
        let to = pt(last.x + last.w * k, r.bottom() + 5.0);
        h.input(Input::Touch { id: 1, phase: TouchPhase::Down, pos: from });
        h.frame();
        for i in 1..=10 {
            h.input(Input::Touch { id: 1, phase: TouchPhase::Move, pos: from.lerp(to, i as f32 / 10.0) });
            h.frame();
        }
        assert_eq!(selection(&h).0..selection(&h).1, a..b + 2, "{name}");
    });
}

#[test]
fn a_space_at_the_end_does_not_move_the_text() {
    use LayoutDirection::*;
    let cases = [(HEBREW, LeftToRight), (HEBREW, RightToLeft), (LATIN, LeftToRight)];
    for (text, direction) in cases {
        for kind in [Kind::Field, Kind::Editor] {
            let short: String = text.chars().take(9).collect();
            let place = |text: &str| characters(&show(kind, text, TextAlign::Start, direction))[0];
            let (a, b) = (place(&short), place(&format!("{short}  ")));
            assert!((a.x - b.x).abs() < 0.1, "{kind:?} {direction:?} {short}: {a:?} {b:?}");
        }
    }
}
