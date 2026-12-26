//! Uses an interface at random: whatever someone does, it must neither crash nor get stuck.

use liquid_rust::*;
use std::cell::RefCell;

/// The same numbers for the same seed on every system.
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % n as u64) as usize
    }
    fn unit(&mut self) -> f32 {
        self.below(10_000) as f32 / 9_999.0
    }
    pub fn pick<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }
}

thread_local!(static DONE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });
/// Tells what led to a panic.
struct Report(String);
impl Drop for Report {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let done = DONE.with(|d| d.borrow().clone());
            eprintln!(
                "{} after {} steps, the last being\n{}",
                self.0,
                done.len(),
                done[done.len().saturating_sub(14)..].join("\n")
            );
        }
    }
}

const KEYS: [NamedKey; 17] = [
    NamedKey::Tab,
    NamedKey::Enter,
    NamedKey::Space,
    NamedKey::Escape,
    NamedKey::ArrowLeft,
    NamedKey::ArrowRight,
    NamedKey::ArrowUp,
    NamedKey::ArrowDown,
    NamedKey::Home,
    NamedKey::End,
    NamedKey::PageUp,
    NamedKey::PageDown,
    NamedKey::Backspace,
    NamedKey::Delete,
    NamedKey::F6,
    NamedKey::F10,
    NamedKey::ContextMenu,
];
const TEXTS: [&str; 10] = ["a", " ", "7", "é", "👩‍👩‍👧", "שלום", "\n", "/", "日本", "e\u{301}"];
const SHORTCUTS: [&str; 15] = [
    "cmd+a",
    "cmd+c",
    "cmd+x",
    "cmd+v",
    "cmd+z",
    "cmd+shift+z",
    "cmd+f",
    "cmd+n",
    "cmd+1",
    "cmd+2",
    "cmd+w",
    "cmd+,",
    "cmd+k",
    "ctrl+tab",
    "ctrl+shift+tab",
];

/// Does `steps` things to `h` and checks it all along.
#[allow(dead_code)]
pub fn play<S: 'static>(name: &str, seed: u64, steps: usize, h: &mut Harness<S>) {
    play_with(name, seed, steps, h, |_, _| {}, |_| {});
}
/// Like [`play`], while `shake` changes the state of the app at any moment, and `rest` looks at
/// the interface whenever it has come to rest.
pub fn play_with<S: 'static>(
    name: &str,
    seed: u64,
    steps: usize,
    h: &mut Harness<S>,
    shake: impl Fn(&mut Rng, &mut S),
    rest: impl Fn(&mut Harness<S>),
) {
    DONE.with(|d| d.borrow_mut().clear());
    let _report = Report(format!("{name} with seed {seed}"));
    let mut r = Rng::new(seed);
    let mut touches: Vec<(u64, Point)> = Vec::new();
    for step in 0..steps {
        act(&mut r, h, &mut touches);
        if r.below(12) == 0 {
            let before = r.0;
            h.update(|app| shake(&mut r, app));
            if before != r.0 {
                say(format!("the app changes ({before})"));
            }
        }
        if step % 8 == 0 {
            check(h);
        }
        if r.below(40) == 0 {
            say("rest".into());
            h.run(10.0);
            if h.is_animating() {
                // What is held at the edge of a long list goes on scrolling it.
                let_go(h, &mut touches);
            }
            h.settle();
            check(h);
            check_at_rest(h);
            rest(h);
        }
    }
    // Let go of everything, and it has to be as good as new.
    let_go(h, &mut touches);
    h.input(Input::Modifiers(Modifiers::NONE));
    // All keys belong to an input method that is composing.
    h.ime(ImeEvent::Preedit(String::new(), None));
    h.input(Input::FilesHovered(Vec::new()));
    h.input(Input::PointerLeft);
    h.input(Input::WindowActive(true));
    h.input(Input::System(SystemSettings { reduce_motion: true, ..Default::default() }));
    h.input(Input::Resized { size: Size::new(1120.0, 760.0), scale: 1.0 });
    // Each press closes one thing at most, and some have more to do before that.
    for _ in 0..12 {
        h.key(NamedKey::Escape);
        h.run(0.5);
    }
    assert_eq!(h.open_overlays(), 0, "Escape closes everything");
    // Toasts leave by themselves.
    h.run(12.0);
    h.settle();
    check(h);
    check_at_rest(h);
    rest(h);
}

fn say(s: String) {
    DONE.with(|d| d.borrow_mut().push(s));
}

/// Lifts all fingers and buttons.
fn let_go<S: 'static>(h: &mut Harness<S>, touches: &mut Vec<(u64, Point)>) {
    for (id, pos) in touches.drain(..) {
        h.input(Input::Touch { id, phase: TouchPhase::Up, pos });
    }
    for button in [PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle] {
        h.input(Input::PointerButton { button, pressed: false });
    }
}

fn act<S: 'static>(r: &mut Rng, h: &mut Harness<S>, touches: &mut Vec<(u64, Point)>) {
    let size = h.size();
    let anywhere = |r: &mut Rng| pt(r.unit() * (size.w + 20.0) - 10.0, r.unit() * (size.h + 20.0) - 10.0);
    // Mostly aims at something, as people do.
    let aim = |r: &mut Rng, h: &Harness<S>| {
        let all = h.nodes();
        let n = &all[r.below(all.len())];
        if r.below(5) == 0 {
            return anywhere(r);
        }
        let b = n.rect;
        pt(b.x + b.w * r.unit(), b.y + b.h * r.unit())
    };
    let button = |r: &mut Rng| {
        r.pick(&[PointerButton::Primary, PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle])
    };
    match r.below(36) {
        0..=6 => {
            let (p, button) = (aim(r, h), button(r));
            say(format!("click {button:?} at {p:?}"));
            h.move_to(p);
            for _ in 0..1 + r.below(8) / 7 {
                h.input(Input::PointerButton { button, pressed: true });
                h.input(Input::PointerButton { button, pressed: false });
            }
        }
        7..=8 => {
            let (button, pressed) = (button(r), r.below(2) == 0);
            say(format!("{button:?} pressed: {pressed}"));
            h.input(Input::PointerButton { button, pressed });
        }
        9..=11 => {
            let p = aim(r, h);
            say(format!("move to {p:?}"));
            h.move_to(p);
        }
        12..=13 => {
            let (a, b) = (aim(r, h), aim(r, h));
            say(format!("drag from {a:?} to {b:?}"));
            h.move_to(a);
            h.press();
            for i in 1..=4 {
                h.move_to(a.lerp(b, i as f32 / 4.0));
                h.run(0.02);
            }
            h.release();
        }
        14..=15 => {
            let p = aim(r, h);
            let delta = pt((r.unit() - 0.5) * 200.0 * (r.below(3) == 0) as u8 as f32, (r.unit() - 0.5) * 900.0);
            let (precise, phase) = (
                r.below(2) == 0,
                r.pick(&[WheelPhase::Began, WheelPhase::Moved, WheelPhase::Moved, WheelPhase::Ended]),
            );
            // Notches do not begin or end.
            let phase = if precise { phase } else { WheelPhase::Moved };
            say(format!("wheel {delta:?} {phase:?} precise: {precise} at {p:?}"));
            h.move_to(p);
            h.input(Input::Wheel { delta, precise, phase });
        }
        16..=18 => {
            // Several fingers, each of which goes down, moves and leaves.
            let at = r.below(3);
            if let Some(&mut (id, ref mut pos)) = touches.get_mut(at) {
                let phase =
                    r.pick(&[TouchPhase::Move, TouchPhase::Move, TouchPhase::Move, TouchPhase::Up, TouchPhase::Cancel]);
                *pos = pt(pos.x + (r.unit() - 0.5) * 160.0, pos.y + (r.unit() - 0.5) * 300.0);
                let pos = *pos;
                say(format!("finger {id} {phase:?} {pos:?}"));
                if phase != TouchPhase::Move {
                    touches.remove(at);
                }
                h.input(Input::Touch { id, phase, pos });
            } else {
                let (id, pos) = (r.below(1000) as u64 + 10, aim(r, h));
                if touches.iter().all(|t| t.0 != id) {
                    say(format!("finger {id} down at {pos:?}"));
                    touches.push((id, pos));
                    h.input(Input::Touch { id, phase: TouchPhase::Down, pos });
                }
            }
        }
        19..=22 => {
            let k = r.pick(&KEYS);
            let mods =
                Modifiers { shift: r.below(4) == 0, ctrl: r.below(8) == 0, alt: r.below(12) == 0, ..Modifiers::NONE };
            say(format!("key {k:?} {mods:?}"));
            h.key_with(k, mods);
        }
        23..=24 => {
            let t = r.pick(&TEXTS);
            say(format!("type {t:?}"));
            h.type_text(t);
        }
        25 => {
            let s = r.pick(&SHORTCUTS);
            say(format!("shortcut {s}"));
            h.shortcut(s);
        }
        26 => {
            let e = match r.below(4) {
                0 => ImeEvent::Commit("漢字".into()),
                1 => ImeEvent::Preedit(String::new(), None),
                2 => ImeEvent::Preedit("かん".into(), None),
                _ => ImeEvent::Preedit("かん".into(), Some((3, 6))),
            };
            say(format!("{e:?}"));
            h.ime(e);
        }
        27 => {
            let (w, hh) =
                r.pick(&[(1120.0, 760.0), (390.0, 800.0), (700.0, 500.0), (120.0, 90.0), (1.0, 1.0), (2400.0, 300.0)]);
            let scale = r.pick(&[1.0, 1.25, 1.5, 2.0]);
            say(format!("resize to {w} x {hh} at {scale}"));
            h.input(Input::Resized { size: Size::new(w, hh), scale });
        }
        28 => {
            let s = SystemSettings {
                appearance: r.pick(&[Appearance::Light, Appearance::Dark]),
                reduce_motion: r.below(3) == 0,
                reduce_transparency: r.below(4) == 0,
                increase_contrast: r.below(4) == 0,
                region: r.pick(&["US", "DE", "EG", "JP"]).to_string(),
                ..Default::default()
            };
            say(format!("{s:?}"));
            h.input(Input::System(s));
        }
        29 => {
            let i = match r.below(6) {
                0 => Input::WindowActive(false),
                1 => Input::WindowActive(true),
                2 => Input::PointerLeft,
                3 => Input::Pinch((r.unit() - 0.5) * 0.4),
                4 => Input::FilesHovered(vec!["/tmp/a.txt".into()]),
                _ => Input::FilesDropped(vec!["/tmp/a.txt".into()]),
            };
            say(format!("{i:?}"));
            h.input(i);
        }
        34 if r.below(3) == 0 => {
            let direction = r.pick(&[LayoutDirection::LeftToRight, LayoutDirection::RightToLeft]);
            let language = r.pick(&["en", "de", "ar", "ja", "th"]);
            say(format!("{direction:?} {language}"));
            let (direction, language) = ((r.below(2) == 0).then_some(direction), Some(language.to_string()));
            let languages = vec!["en".into(), "de".into(), "ar".into(), "ja".into(), "th".into()];
            h.settings(Settings { direction, language, languages, ..Default::default() });
        }
        30..=31 => {
            // A screen reader may act on anything, and on what has just gone.
            let all = h.nodes();
            let n = &all[r.below(all.len())];
            let actions: Vec<_> = [
                accesskit::Action::Click,
                accesskit::Action::Focus,
                accesskit::Action::Increment,
                accesskit::Action::Decrement,
                accesskit::Action::ScrollIntoView,
                accesskit::Action::Expand,
                accesskit::Action::Collapse,
            ]
            .into_iter()
            .filter(|a| n.node.supports_action(*a))
            .collect();
            if !actions.is_empty() {
                let action = r.pick(&actions);
                say(format!("screen reader: {action:?} on {:?} {:?}", n.role, n.label));
                let target_node = n.id;
                if r.below(4) == 0 {
                    h.key(NamedKey::Escape);
                }
                let target_tree = accesskit::TreeId::ROOT;
                h.input(Input::Access(accesskit::ActionRequest { action, target_node, target_tree, data: None }));
            }
        }
        32..=33 => {
            // Two fingers on a trackpad from their landing to their leaving, mostly straight
            // up, down or sideways, and sometimes the momentum of macOS.
            let (p, far) = (aim(r, h), (r.unit() - 0.5) * 700.0);
            let way = if r.below(2) == 0 { pt(far, far * 0.1) } else { pt(far * 0.1, far) };
            let (n, coasts) = (1 + r.below(12), r.below(3) == 0);
            say(format!("two fingers at {p:?} by {way:?} in {n} steps, momentum: {coasts}"));
            h.move_to(p);
            let mut send = |delta, phase| {
                h.input(Input::Wheel { delta, precise: true, phase });
                h.step(0.008);
            };
            send(Point::ZERO, WheelPhase::Began);
            (0..n).for_each(|_| send(way / n as f32, WheelPhase::Moved));
            send(Point::ZERO, WheelPhase::Ended);
            if coasts {
                send(way / n as f32, WheelPhase::Began);
                (0..n).for_each(|i| send(way / (n + i) as f32, WheelPhase::Moved));
                send(Point::ZERO, WheelPhase::Ended);
            }
        }
        _ => {
            let t = r.pick(&[0.0, 0.016, 0.1, 0.4, 1.0]);
            say(format!("wait {t}"));
            h.run(t);
        }
    }
    h.step(r.pick(&[0.0, 0.004, 0.016, 0.05]));
}

/// Roles of things that do something, and need a name for that.
const CONTROLS: [accesskit::Role; 14] = {
    use accesskit::Role::*;
    [
        Button,
        CheckBox,
        Switch,
        Slider,
        TextInput,
        MultilineTextInput,
        ComboBox,
        Tab,
        MenuItem,
        RadioButton,
        SpinButton,
        ColumnHeader,
        Link,
        SearchInput,
    ]
};

/// Where nothing fits, estimates and the last few pixels decide what is seen of it.
fn is_tiny<S: 'static>(h: &Harness<S>) -> bool {
    h.size().w.min(h.size().h) < 100.0
}
/// What has to be true whenever nothing moves.
fn check_at_rest<S: 'static>(h: &mut Harness<S>) {
    for n in h.nodes() {
        let (y, lo, hi) = (n.node.scroll_y(), n.node.scroll_y_min(), n.node.scroll_y_max());
        if let (Some(y), Some(lo), Some(hi)) = (y, lo, hi) {
            // Fingers may hold it beyond an end.
            let least = if h.is_held() { -1.0e4 } else { lo - 0.51 };
            assert!(
                y >= least && (h.is_held() || y <= hi + 0.51),
                "{:?} {:?} is at {y} of {lo} to {hi}",
                n.role,
                n.label
            );
        }
    }
    if is_tiny(h) {
        return;
    }
    // Scroll indicators fade after a while.
    h.run(1.2);
    h.settle();
    // Measuring more rows of a list tells the indicator more about its length.
    let drawn = |h: &Harness<S>| {
        let mut all = h.drawn();
        all.retain(|d| d.kind != "fill" || d.radius < 1.0e4 || d.rect.w.min(d.rect.h) > 10.0);
        all
    };
    let before = drawn(h);
    h.update(|_| {});
    compare(&before, &drawn(h), "the same state looks different when it is built again");
}
/// An interface that nobody has used, with the same state, has to look like this one, unless
/// something is scrolled or open that the app does not know about.
#[allow(dead_code)]
pub fn compare_with_unused<S: Clone + std::fmt::Debug + 'static>(h: &mut Harness<S>) {
    if h.is_held() || is_tiny(h) {
        return;
    }
    let rest = |h: &mut Harness<S>| {
        h.input(Input::PointerLeft);
        h.input(Input::WindowActive(false));
        h.settle();
        h.run(1.5);
        h.settle();
    };
    // Leaving a field may change the state.
    rest(h);
    let mut other = h.unused(h.state.clone());
    rest(&mut other);
    let (a, b) = (h.offsets(), other.offsets());
    let as_far = a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.distance(*b) < 0.02);
    // A window may ask for changes when it opens, such as to close a sidebar without room.
    let same = format!("{:?}", h.state) == format!("{:?}", other.state);
    // Text shows its selection only while it has the focus.
    let selected = h.focused().is_some_and(|n| n.node.text_selection().is_some());
    if as_far && same && !selected && h.open_overlays() == other.open_overlays() {
        // What was used last may lie on top.
        let sorted = |h: &Harness<S>| {
            let mut all = h.drawn();
            // These turn.
            all.retain(|d| d.kind != "line");
            all.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y).then_with(|| format!("{a:?}").cmp(&format!("{b:?}"))));
            all
        };
        compare(&sorted(&other), &sorted(h), "use has left traces");
    }
    h.input(Input::WindowActive(true));
}
/// Fails with the first difference between two frames.
pub fn compare(a: &[Drawn], b: &[Drawn], what: &str) {
    let near = |a: &Drawn, b: &Drawn| {
        let (p, q) = (a.rect, b.rect);
        let far = [p.x - q.x, p.y - q.y, p.w - q.w, p.h - q.h].iter().any(|d| d.abs() > 0.02);
        a.kind == b.kind && a.id == b.id && !far && (a.alpha - b.alpha).abs() < 0.01
    };
    let seen = |d: &[Drawn]| d.iter().filter(|d| d.alpha > 0.005).cloned().collect::<Vec<_>>();
    let (a, b) = (seen(a), seen(b));
    let same = |i: &usize| matches!((a.get(*i), b.get(*i)), (Some(a), Some(b)) if near(a, b));
    if let Some(i) = (0..a.len().max(b.len())).find(|i| !same(i)) {
        let line = |d: &Drawn| format!("  {} {} {:?} radius {} alpha {}", d.kind, d.id, d.rect, d.radius, d.alpha);
        let part = |d: &[Drawn]| d.iter().skip(i.saturating_sub(1)).take(5).map(line).collect::<Vec<_>>().join("\n");
        panic!("{what}, from item {i} of {} and {}:\n{}\ninstead of\n{}", a.len(), b.len(), part(&b), part(&a));
    }
}

/// What always has to be true.
fn check<S: 'static>(h: &Harness<S>) {
    assert_eq!(h.faults(), Vec::<String>::new());
    for n in h.nodes() {
        let named = !n.label.trim().is_empty() || n.node.description().is_some();
        assert!(named || !CONTROLS.contains(&n.role), "a {:?} at {:?} has no name", n.role, n.rect);
    }
    let tree = h.access_tree();
    let ids: std::collections::HashSet<_> = tree.nodes.iter().map(|n| n.0).collect();
    assert_eq!(ids.len(), tree.nodes.len(), "two elements share an id");
    assert!(ids.contains(&tree.focus), "the focused element is not there");
    for (id, n) in &tree.nodes {
        for c in n.children() {
            assert!(ids.contains(c), "{id:?} has a child that is not there");
        }
        if let Some(b) = n.bounds() {
            assert!([b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.is_finite()), "{:?} is at {b:?}", n.role());
        }
    }
    for d in h.drawn() {
        let s = format!("{d:?}");
        assert!(!s.contains("NaN") && !s.contains("inf"), "drawn at no place: {s}");
    }
}
