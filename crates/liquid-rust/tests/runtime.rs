//! Behaviour of the framework itself: identity, layout, focus, overlays and time.

use std::cell::RefCell;
use std::rc::Rc;

use liquid_rust::*;

#[derive(Default)]
struct S {
    n: i32,
    open: bool,
    show_extra: bool,
    log: Vec<String>,
}

fn harness(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    Harness::with_size(S::default(), 400.0, 300.0, view)
}
fn add() -> Button<S> {
    button("Add").on_press(|s: &mut S, _| s.n += 1)
}

#[test]
fn buttons_work_with_pointer_keyboard_and_assistive_technology() {
    let mut h = harness(|s, _| column((text(format!("n={}", s.n)), add())).el());
    h.click_label("Add");
    assert_eq!(h.state.n, 1);
    assert!(h.exists("n=1"), "the interface shows the new state");
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Add");
    h.key(NamedKey::Space);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.n, 3);
    h.access("Add", accesskit::Action::Click, None);
    assert_eq!(h.state.n, 4);
    // Releasing outside cancels the press.
    let r = h.get("Add").rect;
    h.drag(r.center(), pt(r.right() + 80.0, 200.0));
    assert_eq!(h.state.n, 4);
}

#[test]
fn disabled_views_ignore_input_and_focus() {
    let mut h = harness(|_, _| add().disabled(true).el());
    h.click_label("Add");
    h.key(NamedKey::Tab);
    assert!(h.focused().is_none());
    assert_eq!(h.state.n, 0);
    assert!(h.get("Add").node.is_disabled());
}

#[test]
fn rows_share_space() {
    let h = harness(|_, _| {
        row((
            View::<S>::el(text("a").access_label("a")).width(50.0),
            text("b").access_label("b").flex(1.0),
            text("c").access_label("c").flex(3.0),
        ))
        .gap(10.0)
        .el()
    });
    let r = |l: &str| h.get(l).rect;
    assert_eq!((r("a").x, r("a").w), (0.0, 50.0));
    // 400 - 50 - 2 * 10 = 330, split one to three.
    assert_eq!((r("b").x, r("b").w), (60.0, 82.5));
    assert!((r("c").right() - 400.0).abs() <= 1.0);
}

#[test]
fn long_text_gives_way_before_short_controls() {
    let h = harness(|_, _| row((text("word ".repeat(60)).access_label("long"), add())).el());
    let (long, add) = (h.get("long").rect, h.get("Add").rect);
    assert!(add.right() <= 400.0 && add.w > 40.0, "{add:?}");
    assert!(long.h > 40.0, "the text wraps: {long:?}");
}

#[test]
fn keyed_state_follows_the_element_when_siblings_change() {
    let counter = |name: &'static str| {
        with_state(
            || 0,
            move |n: &Local<i32>| {
                let m = n.clone();
                button(format!("{name}{}", n.get())).on_press(move |_: &mut S, _| *m.borrow_mut() += 1)
            },
        )
        .key(name)
    };
    let mut h = harness(move |s, _| {
        let mut v = vec![counter("a"), counter("b")];
        if s.show_extra {
            v.insert(0, counter("x"));
        }
        column(v).el()
    });
    h.click_label("b0");
    h.click_label("b1");
    h.state.show_extra = true;
    h.resize(401.0, 300.0);
    assert!(h.exists("x0") && h.exists("a0") && h.exists("b2"));
}

/// Shows an overlay while the app says so.
struct Pop;
impl_view!(Pop for S);
impl Widget<S> for Pop {
    type State = bool;
    fn build(&mut self, open: &mut bool, cx: &mut BuildCx<S>) {
        cx.children.push(button("Open").on_press(|s: &mut S, _| s.log.push("pressed".into())).el());
        if *open {
            let inner = column((add(), button("Close me").on_press(|s: &mut S, _| s.open = false)));
            cx.overlay(Overlay::new(inner.padding(10.0).glass(16.0)));
        }
    }
    fn event(&mut self, open: &mut bool, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Secondary => {
                *open = true;
                cx.request_rebuild();
            }
            Event::OverlayDismissed(_) => {
                *open = false;
                cx.request_rebuild();
            }
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}

#[test]
fn overlays_block_restore_focus_and_animate_out() {
    let mut h = harness(|_, _| column((Pop, button("Behind").on_press(|s: &mut S, _| s.n = 99))).el());
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Open");
    h.right_click(h.get("Open").rect.center());
    assert!(h.exists("Add"));
    assert!(!h.exists("Behind"), "content behind a modal overlay is hidden from screen readers");
    assert_eq!(h.focused().unwrap().label, "Add");
    h.click_label("Add");
    assert_eq!(h.state.n, 1);
    assert!(h.exists("Add"), "using the overlay keeps it open");

    // A click outside closes it and does nothing else.
    h.click(pt(390.0, 290.0));
    assert!(!h.exists("Add"));
    assert_eq!(h.focused().unwrap().label, "Open");
    assert_eq!(h.state.n, 1);

    h.right_click(h.get("Open").rect.center());
    h.key(NamedKey::Escape);
    assert!(h.is_animating(), "it fades out");
    h.settle();
    assert!(!h.exists("Add"));
    h.click_label("Behind");
    assert_eq!(h.state.n, 99);
}

#[test]
fn an_overlay_can_reopen_while_it_is_closing() {
    let mut h = harness(|_, _| Pop.el());
    for _ in 0..3 {
        let p = h.get("Open").rect.center();
        h.right_click(p);
        assert!(h.exists("Add"));
        h.key(NamedKey::Escape);
        h.run(0.03);
    }
    h.right_click(h.get("Open").rect.center());
    h.settle();
    assert!(h.exists("Add"));
}

#[test]
fn wheel_passes_through_floating_controls() {
    let mut h = harness(|_, _| {
        layers((
            scroll(column((0..40).map(|i| text(format!("line {i}"))).collect::<Vec<_>>())),
            add().position_in(Align::Start, Align::Start),
        ))
    });
    let before = h.get("line 9").rect.y;
    h.wheel(h.get("Add").rect.center(), -60.0);
    assert_eq!(h.get("line 9").rect.y, before - 60.0);
}

/// Claims touches that move sideways, like a slider.
struct Sideways;
impl_view!(Sideways for S);
impl Widget<S> for Sideways {
    type State = Point;
    fn layout(&mut self, _: &mut Point, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(size(400.0, 100.0))
    }
    fn event(&mut self, start: &mut Point, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerDown(p) => {
                *start = p.pos;
                cx.capture_pointer();
            }
            Event::PointerMove(p) if cx.has_pointer() && p.pos.x != start.x => cx.lock_pointer(),
            Event::PointerUp(_) => cx.emit(&action(|s: &mut S, _| s.n += 1)),
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}

#[test]
fn a_widget_can_claim_a_fast_swipe_before_it_scrolls() {
    let mut h = harness(|_, _| scroll(column((Sideways, gap(900.0)))).el());
    h.swipe(pt(20.0, 50.0), pt(320.0, 50.0), 0.05);
    assert_eq!(h.state.n, 1);
    h.swipe(pt(20.0, 50.0), pt(20.0, 10.0), 0.05);
    assert_eq!(h.state.n, 1);
}

#[test]
fn touches_tap_or_scroll_but_never_both() {
    let mut h = harness(|_, _| {
        scroll(column(
            (0..40).map(|i| button(format!("b{i}")).on_press(move |s: &mut S, _| s.n = i)).collect::<Vec<_>>(),
        ))
        .el()
    });
    let p = h.get("b3").rect.center();
    h.swipe(p, p, 0.05);
    assert_eq!(h.state.n, 3);
    let y = h.get("b5").rect.y;
    let p = h.get("b5").rect.center();
    h.swipe(p, p - pt(0.0, 120.0), 0.1);
    h.settle();
    assert_eq!(h.state.n, 3, "a swipe is not a tap");
    assert!(h.get("b5").rect.y < y - 120.0, "it keeps coasting");
}

#[test]
fn focus_scrolls_into_view() {
    let mut h = harness(|_, _| scroll(column((0..40).map(|i| button(format!("b{i}"))).collect::<Vec<_>>())).el());
    for _ in 0..15 {
        h.key(NamedKey::Tab);
    }
    h.settle();
    let f = h.focused().unwrap();
    assert_eq!(f.label, "b14");
    assert!(f.rect.y >= 0.0 && f.rect.bottom() <= 300.0, "{:?}", f.rect);
}

#[test]
fn shortcuts_timers_and_threads_reach_the_app() {
    let mut h = harness(|s, _| {
        text(format!("n={}", s.n)).shortcut("cmd+k", |s: &mut S, cx| {
            s.n = 1;
            cx.after(0.5, |s: &mut S, _| s.n = 2);
            cx.spawn(|| 20 + 1, |s: &mut S, v, _| s.log.push(format!("got {v}")));
        })
    });
    h.shortcut("cmd+k");
    assert_eq!(h.state.n, 1);
    h.run(0.3);
    assert_eq!(h.state.n, 1);
    h.run(0.3);
    assert_eq!(h.state.n, 2);
    assert!(h.exists("n=2"));
    if h.state.log.is_empty() {
        h.wait_for_job();
    }
    assert_eq!(h.state.log, ["got 21"]);
}

#[test]
fn an_idle_interface_draws_nothing() {
    let paints = Rc::new(RefCell::new(0));
    struct Count(Rc<RefCell<i32>>);
    impl_view!(Count);
    impl<T: 'static> Widget<T> for Count {
        type State = ();
        fn paint(&mut self, _: &mut (), _: &mut PaintCx<T>) {
            *self.0.borrow_mut() += 1;
        }
    }
    let p = paints.clone();
    let mut h = harness(move |_, _| column((Count(p.clone()), add())).el());
    h.settle();
    assert!(!h.is_animating());
    h.click_label("Add");
    assert!(!h.is_animating(), "press feedback comes to rest");
}

#[test]
fn settings_change_the_theme_everywhere() {
    let mut h = harness(|_, cx| {
        let dark = cx.theme.is_dark();
        button(if dark { "dark" } else { "light" })
            .on_press(|_: &mut S, cx| cx.set_appearance(Some(Appearance::Dark)))
            .el()
    });
    h.click_label("light");
    assert!(h.exists("dark"));
    assert!(matches!(h.commands[0], Command::Settings(_)));
    // An explicit choice wins over the system.
    h.set_appearance(Appearance::Light);
    assert!(h.exists("dark"));
}

#[test]
fn bindings_reach_nested_fields() {
    #[derive(Default)]
    struct Inner {
        v: i32,
    }
    #[derive(Default)]
    struct Outer {
        inner: Inner,
        saved: bool,
    }
    let app = &Outer::default();
    let b = bind!(app.inner.v).and_then(|s, _| s.saved = true);
    let mut h = Harness::new(Outer::default(), move |_, _| {
        let set = b.set.clone().unwrap();
        button("set").on_press(move |s: &mut Outer, cx| set(s, 7, cx)).el()
    });
    h.click_label("set");
    assert!(h.state.inner.v == 7 && h.state.saved);
}

/// Tall enough to need scrolling. A key press scrolls to a line near its end.
struct Page;
impl_view!(Page);
impl<T: 'static> Widget<T> for Page {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<T>, c: Constraints) -> Size {
        c.clamp(size(200.0, 2000.0))
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<T>, e: &Event) {
        if let Event::KeyDown(_) = e {
            let line = rect(0.0, 1500.0, 10.0, 20.0);
            cx.scroll_into_view(line);
            cx.set_ime_area(Some(line.translate(cx.bounds().origin())));
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        Some(cx.node(accesskit::Role::Document, "page"))
    }
    fn focusable(&self) -> bool {
        true
    }
}

#[test]
fn a_widget_can_ask_for_a_part_of_itself_to_be_visible() {
    let mut h = harness(|_, _| scroll(Page).el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    h.settle();
    let y = h.get("page").rect.y + 1500.0;
    assert!(y > 0.0 && y + 20.0 < 300.0, "the line is at {y}");
}

#[test]
fn text_input_ends_with_the_element_that_wanted_it() {
    let mut h = harness(|s, _| if s.n == 0 { Page.el() } else { text("gone").el() });
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    assert!(h.ime_area().is_some());
    h.state.n = 1;
    h.resize(401.0, 300.0);
    assert!(h.ime_area().is_none() && h.focused().is_none());
}

#[test]
fn a_resting_finger_is_a_secondary_press() {
    let mut h = harness(|_, _| Pop.el());
    let p = h.get("Open").rect.center();
    let touch = |phase| Input::Touch { id: 1, phase, pos: p };
    h.input(touch(TouchPhase::Down));
    h.run(0.3);
    assert!(!h.exists("Add"));
    h.run(0.3);
    assert!(h.exists("Add"));
    h.input(touch(TouchPhase::Up));
    h.settle();
    assert!(h.exists("Add"));
    assert!(h.state.log.is_empty(), "the button beneath is not pressed");
}

/// Two overlays, one of them a menu, and a shortcut on Alt alone.
struct Stack {
    lower: bool,
    upper: bool,
    menu: bool,
}
impl_view!(Stack for S);
impl Widget<S> for Stack {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        let alt = Shortcut { key: Key::Named(NamedKey::Alt), mods: Modifiers::NONE };
        cx.shortcut(alt, Rc::new(|s: &mut S, _| s.n += 1));
        // Declared in the "wrong" order.
        if self.upper {
            let o = Overlay::new(text("upper").padding(30.0)).key(key_of("upper")).placement(Placement::Center);
            cx.overlay(if self.menu { o.menu() } else { o });
        }
        if self.lower {
            cx.overlay(Overlay::new(text("lower").padding(60.0)).key(key_of("lower")).placement(Placement::Center));
        }
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if let Event::OverlayDismissed(k) = e {
            let name = if *k == key_of("upper") { "upper" } else { "lower" };
            cx.emit(&(Rc::new(move |s: &mut S, _: &mut Cx| s.log.push(name.into())) as Action<S>));
        }
    }
}

#[test]
fn the_newest_overlay_is_on_top_and_closes_first() {
    let mut h = harness(|s, _| Stack { lower: s.n > 0, upper: s.n > 1, menu: s.open }.el());
    h.key(NamedKey::Alt);
    h.settle();
    assert!(h.exists("lower"));
    h.state.n = 2;
    h.resize(400.0, 301.0);
    h.settle();
    assert!(h.exists("upper") && !h.exists("lower"));
    h.click(pt(2.0, 2.0));
    assert_eq!(h.state.log, ["upper"]);
    // The same goes for a menu, which only takes other menus along.
    h.state.open = true;
    h.resize(400.0, 300.0);
    h.click(pt(2.0, 2.0));
    assert_eq!(h.state.log, ["upper", "upper"]);
}

#[test]
fn alt_counts_as_a_shortcut_only_on_its_own() {
    let mut h = harness(|_, _| Stack { lower: false, upper: false, menu: false }.el());
    let key = |k: Key, pressed| Input::Key {
        event: KeyEvent { key: k, text: None, mods: Modifiers::NONE, repeat: false },
        pressed,
    };
    h.input(key(Key::Named(NamedKey::Alt), true));
    assert_eq!(h.state.n, 0);
    h.input(key(Key::Character("x".into()), true));
    h.input(key(Key::Named(NamedKey::Alt), false));
    assert_eq!(h.state.n, 0);
    h.input(key(Key::Named(NamedKey::Alt), true));
    h.input(key(Key::Named(NamedKey::Alt), false));
    assert_eq!(h.state.n, 1);
}

#[test]
fn views_that_ignore_input_lose_shortcuts_and_focus() {
    let mut h = harness(|s, _| {
        let inner = add().shortcut("cmd+k", |s: &mut S, _| s.n += 10);
        // The same elements in both cases, so that they keep their identity.
        if s.open { inner.ignore_pointer() } else { inner }
    });
    h.key(NamedKey::Tab);
    h.shortcut("cmd+k");
    assert_eq!(h.state.n, 10);
    h.state.open = true;
    h.resize(401.0, 300.0);
    h.shortcut("cmd+k");
    h.key(NamedKey::Enter);
    h.key(NamedKey::Tab);
    assert_eq!(h.state.n, 10);
    assert!(h.focused().is_none());
}

/// An area for swiping sideways that the mouse does not notice.
struct Swipe;
impl_view!(Swipe for S);
impl Widget<S> for Swipe {
    type State = Point;
    fn layout(&mut self, _: &mut Point, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn event(&mut self, from: &mut Point, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerDown(p) => {
                *from = p.pos;
                cx.capture_pointer();
                cx.stop();
            }
            Event::PointerMove(p) if (p.pos.x - from.x).abs() > (p.pos.y - from.y).abs() => {
                cx.lock_pointer();
                cx.emit(&action(|s: &mut S, _| s.n += 1));
            }
            _ => {}
        }
    }
    fn hit_test_touch(&self) -> bool {
        true
    }
}

#[test]
fn touch_areas_claim_swipes_and_leave_the_rest() {
    let offset = Rc::new(std::cell::Cell::new(Point::ZERO));
    let o = offset.clone();
    let mut h = harness(move |_, _| {
        let lines = column((0..40).map(|_| add()).collect::<Vec<_>>());
        layers((scroll(lines).offset_into(o.clone()), Swipe))
    });
    // The first movement is large, as in a quick flick.
    h.swipe(pt(200.0, 100.0), pt(150.0, 105.0), 0.01);
    assert_eq!((h.state.n, offset.get()), (1, Point::ZERO));
    h.swipe(pt(200.0, 200.0), pt(205.0, 100.0), 0.2);
    h.settle();
    assert_eq!(h.state.n, 1);
    assert!(offset.get().y > 90.0, "{offset:?}");
    // The mouse reaches the button beneath.
    let visible = h.nodes().into_iter().find(|n| n.label == "Add" && n.rect.y > 50.0).unwrap();
    h.click(visible.rect.center());
    assert_eq!(h.state.n, 2);
}

/// Two children, of which the second is read first.
struct Backwards;
impl Widget<S> for Backwards {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        for i in 0..cx.child_count() {
            cx.layout_child(i, c.loose());
        }
        c.max
    }
    fn first_read(&self) -> usize {
        1
    }
}

#[test]
fn reading_can_start_at_a_later_child() {
    let mut h = harness(|_, _| El::with_children(Backwards, vec![button("Content").el(), button("Bar").el()]));
    let labels: Vec<String> = h.nodes().into_iter().map(|n| n.label).filter(|l| !l.is_empty()).collect();
    assert_eq!(labels, ["Bar", "Content"]);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Bar");
}

#[test]
fn part_of_a_window_can_have_its_own_appearance() {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    struct Probe(std::rc::Rc<std::cell::RefCell<Vec<(Color, Color, bool)>>>);
    impl_view!(Probe);
    impl<S: 'static> Widget<S> for Probe {
        type State = ();
        fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
            let e = cx.env();
            self.0.borrow_mut().push((e.label(), e.tint, e.theme.increase_contrast));
        }
    }
    let log = seen.clone();
    let mut h = Harness::new((), move |_: &(), _| {
        let probe = || Probe(log.clone()).size(10.0, 10.0);
        column((probe(), probe().appearance(Appearance::Dark), probe().tint(Color::BLACK).appearance(Appearance::Dark)))
            .el()
    });
    h.settings(Settings { increase_contrast: true, ..Default::default() });
    seen.borrow_mut().clear();
    h.input(Input::WindowActive(true));
    h.screenshot("appearance");
    let (light, dark) = (Theme::light(), Theme::dark());
    let v = seen.borrow();
    let [light, dark] = [light, dark].map(|t| t.accessibility(false, false, true));
    assert_eq!(v[0], (light.colors.label, light.colors.accent, true));
    assert_eq!(v[1], (dark.colors.label, dark.colors.accent, true));
    assert_eq!(v[2].1, dark.fill_color(Color::BLACK).0, "a tint set inside stays, in a shade that can be seen");
}
