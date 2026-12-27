//! Fingers, trackpads and wheels, the way real ones report what they do.

use liquid_rust::*;

#[derive(Default)]
struct S {
    selected: Option<usize>,
    open: bool,
    hour: usize,
    zoom: f32,
}
type H = Harness<S>;

fn harness(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> H {
    let mut h = Harness::with_size(S::default(), 400.0, 400.0, view);
    h.settle();
    h
}
fn rows(name: &'static str, n: usize) -> El<S> {
    column((0..n).map(|i| text(format!("{name} {i}")).height(40.0)).collect::<Vec<_>>()).gap(0.0).fill_width().el()
}
fn list(s: &S, _: &ViewCx) -> El<S> {
    lazy_list(1000, |_: &S, i| text(format!("row {i}")).height(40.0)).selection(bind!(s.selected)).el()
}
/// How far the content with this row 0 has scrolled within the window. The row has to exist.
fn y(h: &H, label: &str) -> f32 {
    h.get(label).rect.y
}
/// How far a list of rows that are 40 high has scrolled.
fn position(h: &H) -> f32 {
    let all = h.nodes().into_iter().filter(|n| n.role == accesskit::Role::ListItem);
    let row = all.min_by(|a, b| a.rect.y.abs().total_cmp(&b.rect.y.abs())).unwrap();
    row.label.trim_start_matches("row ").parse::<f32>().unwrap() * 40.0 - row.rect.y
}
fn touch(h: &mut H, phase: TouchPhase, pos: Point) {
    h.input(Input::Touch { id: 1, phase, pos });
}
fn fingers(h: &mut H, phase: WheelPhase, delta: Point) {
    h.input(Input::Wheel { delta, precise: true, phase });
}
fn notch(h: &mut H, dy: f32) {
    h.input(Input::Wheel { delta: pt(0.0, dy), precise: false, phase: WheelPhase::Moved });
}

/// A finger on a screen that reports it 120 times per second, a little shaky and not quite
/// on time, while 60 frames per second are shown.
fn drag(h: &mut H, from: Point, way: Point, seconds: f64) -> Point {
    let steps = (seconds * 120.0).round() as usize;
    let mut p = from;
    for i in 1..=steps {
        let shake = pt((i * 7 % 5) as f32 - 2.0, (i * 3 % 5) as f32 - 2.0) * 0.2;
        p = from + way * (i as f32 / steps as f32) + shake;
        h.step(1.0 / 120.0 + ((i % 3) as f64 - 1.0) * 0.001);
        touch(h, TouchPhase::Move, p);
    }
    p
}
fn flick(h: &mut H, from: Point, way: Point) {
    touch(h, TouchPhase::Down, from);
    let p = drag(h, from, way, 0.08);
    touch(h, TouchPhase::Up, p);
}

/// A picture, for example, that says how large it has become.
struct Zoomable;
impl Widget<S> for Zoomable {
    type State = ();
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        if let Event::Pinch(_, k) = e {
            let k = *k;
            cx.emit(
                &(std::rc::Rc::new(move |s: &mut S, _: &mut Cx| s.zoom = (1.0 + s.zoom) * (1.0 + k) - 1.0)
                    as Action<S>),
            );
            cx.stop();
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}

#[test]
fn the_wheel_enlarges_with_control_and_scrolls_without() {
    let mut h = harness(|_, _| {
        let picture = El::with_children(Zoomable, vec![text("picture").height(100.0).width(400.0)]);
        scroll(column((picture, rows("row", 40)))).el()
    });
    h.move_to(pt(200.0, 50.0));
    h.input(Input::Modifiers(Modifiers { ctrl: true, ..Default::default() }));
    notch(&mut h, 60.0);
    h.settle();
    if cfg!(target_os = "macos") {
        // There, all of the screen becomes larger.
        return assert_eq!(h.state.zoom, 0.0);
    }
    assert!((h.state.zoom - 0.15).abs() < 0.01, "by {}", h.state.zoom);
    assert_eq!(y(&h, "picture"), 0.0, "and it stays where it is");
    notch(&mut h, -60.0);
    h.settle();
    assert!(h.state.zoom.abs() < 1e-3, "back again, to {}", h.state.zoom);
    h.input(Input::Modifiers(Modifiers::default()));
    notch(&mut h, -60.0);
    h.settle();
    assert_eq!(y(&h, "picture"), -60.0);
}

#[test]
fn a_finger_catches_a_moving_list_without_pressing_a_row() {
    let mut h = harness(list);
    let p = pt(200.0, 300.0);
    flick(&mut h, p, pt(0.0, -150.0));
    h.run(0.2);
    let moving = position(&h);
    h.run(0.05);
    assert!(position(&h) > moving + 20.0, "it coasts");
    touch(&mut h, TouchPhase::Down, p);
    let caught = position(&h);
    h.run(0.1);
    assert_eq!(position(&h), caught, "it stops at once");
    touch(&mut h, TouchPhase::Up, p);
    h.settle();
    assert_eq!((position(&h), h.state.selected), (caught, None), "and stays");
    // The next touch is an ordinary one.
    h.click(p);
    assert!(h.state.selected.is_some());
}

#[test]
fn a_caught_list_follows_the_finger_from_the_first_pixel() {
    let mut h = harness(list);
    let p = pt(200.0, 300.0);
    flick(&mut h, p, pt(0.0, -150.0));
    h.run(0.2);
    touch(&mut h, TouchPhase::Down, p);
    let caught = position(&h);
    for i in 1..=5 {
        h.run(1.0 / 60.0);
        touch(&mut h, TouchPhase::Move, p + pt(0.0, 3.0 * i as f32));
        assert!((caught - position(&h) - 3.0 * i as f32).abs() < 0.51, "{i}: {} from {caught}", position(&h));
    }
    touch(&mut h, TouchPhase::Up, p + pt(0.0, 15.0));
}

#[test]
fn a_click_holds_what_glides_so_that_it_hits_what_was_seen() {
    let mut h = harness(list);
    h.move_to(pt(200.0, 210.0));
    for _ in 0..5 {
        notch(&mut h, -120.0);
    }
    h.run(0.08);
    let at = position(&h);
    h.press();
    h.run(0.1);
    h.release();
    h.settle();
    assert_eq!(position(&h), at);
    assert_eq!(h.state.selected, Some(((at + 210.0) / 40.0) as usize));
}

#[test]
fn flicking_again_and_again_gets_further() {
    let way = |times: usize| {
        let mut h = harness(list);
        for _ in 0..times {
            flick(&mut h, pt(200.0, 300.0), pt(0.0, -120.0));
            h.run(0.12);
        }
        h.settle();
        position(&h)
    };
    let (one, four) = (way(1), way(4));
    assert!(four > 3.0 * one, "{one} {four}");
    // Slowly dragging a moving list is no flick.
    let mut h = harness(list);
    flick(&mut h, pt(200.0, 300.0), pt(0.0, -120.0));
    h.run(0.1);
    let before = position(&h);
    touch(&mut h, TouchPhase::Down, pt(200.0, 300.0));
    let p = drag(&mut h, pt(200.0, 300.0), pt(0.0, -20.0), 0.5);
    touch(&mut h, TouchPhase::Up, p);
    h.settle();
    assert!(position(&h) - before < 60.0);
}

/// A page with a list in a frame, between 100 and 300 from the top.
fn nested() -> H {
    harness(|_, _| {
        let inner = scroll(rows("inner", 10)).height(200.0);
        scroll(column((text("top").height(100.0), inner, rows("outer", 20))).gap(0.0)).el()
    })
}

#[test]
fn a_gesture_belongs_to_the_inner_area_unless_that_is_at_its_end() {
    let mut h = nested();
    let p = pt(200.0, 200.0);
    let still = |h: &mut H, way: f32| {
        touch(h, TouchPhase::Down, p);
        let end = drag(h, p, pt(0.0, way), 0.3);
        h.run(0.2);
        touch(h, TouchPhase::Up, end);
        h.settle();
        (y(h, "top"), y(h, "inner 0") - y(h, "top"))
    };
    let (page, inner) = still(&mut h, -60.0);
    assert!(page == 0.0 && (40.0..61.0).contains(&(100.0 - inner)), "{page} {inner}");
    // It goes on to its end, but does not take the page along.
    let (page, inner) = still(&mut h, -250.0);
    assert_eq!((page, inner), (0.0, -100.0));
    // From there it does.
    let (page, inner) = still(&mut h, -60.0);
    assert!((-61.0..-40.0).contains(&page) && inner == -100.0, "{page} {inner}");
    let (back, inner) = still(&mut h, 60.0);
    assert!(back == page && inner > -61.0, "{back} {inner}");
}

#[test]
fn where_nothing_goes_further_the_inner_area_shows_its_end() {
    let mut h = nested();
    let p = pt(200.0, 150.0);
    touch(&mut h, TouchPhase::Down, p);
    let end = drag(&mut h, p, pt(0.0, 100.0), 0.2);
    let pulled = y(&h, "inner 0") - y(&h, "top") - 100.0;
    assert!(y(&h, "top") == 0.0 && (20.0..60.0).contains(&pulled), "{pulled}");
    touch(&mut h, TouchPhase::Up, end);
    h.settle();
    assert_eq!(y(&h, "inner 0"), 100.0);
}

#[test]
fn a_wheel_stays_with_what_it_turns_until_it_rests() {
    let mut h = nested();
    // The inner list comes under the pointer, but the page goes on.
    h.move_to(pt(200.0, 350.0));
    for _ in 0..12 {
        notch(&mut h, -20.0);
        h.run(0.1);
    }
    h.settle();
    assert_eq!(y(&h, "top"), -240.0);
    // The inner list ends, but the page waits.
    let mut h = nested();
    h.move_to(pt(200.0, 200.0));
    for _ in 0..8 {
        notch(&mut h, -60.0);
        h.run(0.1);
    }
    assert_eq!((y(&h, "top"), y(&h, "inner 0")), (0.0, -100.0));
    h.run(0.5);
    notch(&mut h, -60.0);
    h.settle();
    assert_eq!(y(&h, "top"), -60.0);
}

#[test]
fn a_wheel_that_turns_back_does_so_at_once() {
    let mut h = harness(list);
    h.move_to(pt(200.0, 200.0));
    for _ in 0..10 {
        notch(&mut h, -60.0);
    }
    h.run(0.05);
    let at = position(&h);
    notch(&mut h, 60.0);
    h.settle();
    assert_eq!(position(&h), at - 60.0);
}

#[test]
fn trackpads_that_pretend_to_be_wheels_are_followed_closely() {
    let mut h = harness(list);
    h.move_to(pt(200.0, 200.0));
    for _ in 0..60 {
        notch(&mut h, -4.0);
        h.run(1.0 / 60.0);
    }
    assert!(position(&h) > 240.0 - 12.0, "{}", position(&h));
}

/// Momentum as macOS sends it: it begins right after the fingers have left, and also begins
/// in the words of the system.
fn momentum(h: &mut H, speed: f32) {
    let mut v = speed;
    fingers(h, WheelPhase::Began, pt(0.0, v / 60.0));
    while v.abs() > 30.0 {
        h.run(1.0 / 60.0);
        v *= 0.967;
        fingers(h, WheelPhase::Moved, pt(0.0, v / 60.0));
    }
    fingers(h, WheelPhase::Ended, Point::ZERO);
}

#[test]
fn momentum_from_the_system_stays_where_it_began_and_bounces_once() {
    let mut h = nested();
    h.move_to(pt(200.0, 350.0));
    fingers(&mut h, WheelPhase::Began, Point::ZERO);
    for _ in 0..6 {
        h.run(1.0 / 60.0);
        fingers(&mut h, WheelPhase::Moved, pt(0.0, -10.0));
    }
    h.run(1.0 / 60.0);
    fingers(&mut h, WheelPhase::Ended, Point::ZERO);
    momentum(&mut h, -700.0);
    h.settle();
    assert_eq!(y(&h, "inner 0") - y(&h, "top"), 100.0, "the list that came under the pointer stays");
    assert!(y(&h, "top") < -300.0, "{}", y(&h, "top"));

    let mut h = harness(|_, _| scroll(rows("line", 20)).el());
    h.move_to(pt(200.0, 200.0));
    fingers(&mut h, WheelPhase::Began, Point::ZERO);
    h.run(0.05);
    fingers(&mut h, WheelPhase::Moved, pt(0.0, -390.0));
    h.run(0.3);
    fingers(&mut h, WheelPhase::Ended, Point::ZERO);
    let mut v = -900.0f32;
    fingers(&mut h, WheelPhase::Began, pt(0.0, v / 60.0));
    let mut path = Vec::new();
    while v.abs() > 30.0 {
        h.run(1.0 / 60.0);
        v *= 0.967;
        fingers(&mut h, WheelPhase::Moved, pt(0.0, v / 60.0));
        path.push(-y(&h, "line 0") - 400.0);
    }
    let far = path.iter().copied().fold(0.0, f32::max);
    assert!(far > 3.0, "it bounces: {far}");
    let after = path.iter().rposition(|p| *p > 1.0).unwrap();
    assert!(after < 40, "and is back while the system still sends momentum: {path:?}");
}

#[test]
fn a_shaky_start_does_not_decide_the_direction() {
    let mut h = harness(|_, _| {
        let wide = row((0..30).map(|i| text(format!("card {i}")).width(80.0)).collect::<Vec<_>>()).gap(0.0);
        scroll(column((scroll(wide.height(200.0)).horizontal(), rows("line", 30))).gap(0.0)).el()
    });
    h.move_to(pt(200.0, 100.0));
    fingers(&mut h, WheelPhase::Began, pt(-1.0, 0.0));
    for i in 0..20 {
        h.run(1.0 / 60.0);
        fingers(&mut h, WheelPhase::Moved, pt((i % 2) as f32, -6.0));
    }
    assert!(y(&h, "line 0") < 100.0);
    assert_eq!(h.get("card 0").rect.x, 0.0);
}

#[test]
fn content_that_scrolls_both_ways_keeps_to_an_axis_until_the_fingers_turn() {
    let at = |h: &H| h.get("map").rect.origin();
    let mut h = harness(|_, _| {
        let map = text("map").width(3000.0).height(3000.0).access_label("map");
        scroll(map).both().el()
    });
    h.move_to(pt(200.0, 200.0));
    let go = |h: &mut H, steps: usize, d: Point| {
        for _ in 0..steps {
            h.run(1.0 / 60.0);
            fingers(h, WheelPhase::Moved, d);
        }
    };
    fingers(&mut h, WheelPhase::Began, Point::ZERO);
    go(&mut h, 40, pt(-1.0, -10.0));
    assert_eq!(at(&h), pt(0.0, -400.0), "a little drift does not count");
    go(&mut h, 20, pt(-10.0, 0.0));
    assert!(at(&h).x < -120.0, "a turn does: {:?}", at(&h));
    h.run(0.2);
    fingers(&mut h, WheelPhase::Ended, Point::ZERO);
    h.settle();
    let from = at(&h);
    fingers(&mut h, WheelPhase::Began, Point::ZERO);
    go(&mut h, 10, pt(-8.0, -7.0));
    assert_eq!(at(&h) - from, pt(-80.0, -70.0), "and neither does a diagonal need one");
}

#[test]
fn a_sheet_is_pulled_down_by_content_that_is_at_its_start() {
    let mut h = harness(|s, _| {
        button("Open").on_press(|s: &mut S, _| s.open = true).el().sheet(
            s.open,
            |s: &mut S, _| s.open = false,
            || sheet(scroll(rows("line", 30))).title("Lines").detents([0.8]),
        )
    });
    h.click_label("Open");
    h.settle();
    let sheet = |h: &H| h.drawn().iter().find(|d| d.rect.size() == size(36.0, 5.0)).map(|d| d.rect.y).unwrap();
    let (p, top) = (pt(200.0, 250.0), sheet(&h));
    h.move_to(p);
    // Scrolled a little, it scrolls back first.
    let line = y(&h, "line 0");
    notch(&mut h, -60.0);
    h.settle();
    touch(&mut h, TouchPhase::Down, p);
    let end = drag(&mut h, p, pt(0.0, 90.0), 0.3);
    assert!(sheet(&h) == top && y(&h, "line 0") > line);
    h.run(0.2);
    touch(&mut h, TouchPhase::Up, end);
    h.settle();
    // From the start, the sheet comes along.
    touch(&mut h, TouchPhase::Down, p);
    let end = drag(&mut h, p, pt(0.0, 90.0), 0.3);
    assert!((sheet(&h) - top - 85.0).abs() < 10.0, "{}", sheet(&h) - top);
    touch(&mut h, TouchPhase::Up, end);
    h.settle();
    assert!(h.state.open);
    h.swipe(p, p + pt(0.0, 140.0), 0.08);
    h.settle();
    assert!(!h.state.open);
}

#[test]
fn a_sheet_grows_before_its_content_scrolls() {
    let mut h = harness(|s, _| {
        text("Page").sheet(
            s.open,
            |s: &mut S, _| s.open = false,
            || sheet(scroll(rows("line", 30))).title("Lines").detents([0.5, 0.9]),
        )
    });
    h.update(|s| s.open = true);
    h.settle();
    let height = |h: &H| h.nodes().into_iter().find(|n| n.role == accesskit::Role::Dialog).unwrap().rect.h;
    let (p, gap) = (pt(200.0, 350.0), y(&h, "line 0") - y(&h, "Lines"));
    assert_eq!(height(&h), 200.0);
    h.swipe(p, p - pt(0.0, 120.0), 0.3);
    h.settle();
    assert_eq!((height(&h), y(&h, "line 0") - y(&h, "Lines")), (360.0, gap));
    h.swipe(p, p - pt(0.0, 120.0), 0.3);
    h.settle();
    assert!(height(&h) == 360.0 && y(&h, "line 0") - y(&h, "Lines") < gap - 100.0);

    // Once the window is wide, the sheet is a card that does not grow.
    h.update(|s| s.open = false);
    h.settle();
    h.update(|s| s.open = true);
    h.settle();
    h.resize(1000.0, 400.0);
    h.settle();
    let (before, p) = (y(&h, "line 0"), pt(500.0, 300.0));
    h.swipe(p, p - pt(0.0, 120.0), 0.3);
    h.settle();
    assert!(y(&h, "line 0") < before - 100.0);
}

#[test]
fn a_wheel_goes_on_over_a_drum_that_is_at_its_end() {
    let mut h = harness(|s, _| {
        let hours: Vec<_> = (0..5).map(|i| format!("{i} h")).collect();
        scroll(column((wheel_picker(hours, bind!(s.hour)).label("Hours"), rows("line", 30)))).el()
    });
    h.move_to(h.get("Hours").rect.center());
    let from = y(&h, "line 0");
    for _ in 0..8 {
        notch(&mut h, -60.0);
        h.run(0.1);
    }
    assert_eq!((h.state.hour, y(&h, "line 0")), (4, from));
    h.run(0.5);
    notch(&mut h, -60.0);
    h.settle();
    assert_eq!(y(&h, "line 0"), from - 60.0);
}

#[test]
fn the_track_of_an_indicator_turns_pages_and_the_indicator_can_be_dragged() {
    let mut h = harness(list);
    let bar = |h: &H| {
        let mut bars = h.drawn().into_iter().filter(|d| d.rect.right() == 397.0 && d.alpha > 0.3 && d.rect.h < 380.0);
        bars.next_back().map(|d| d.rect)
    };
    assert_eq!(bar(&h), None);
    // It appears when the pointer comes near, and grows.
    h.move_to(pt(392.0, 300.0));
    h.run(0.5);
    assert_eq!(bar(&h).unwrap().w, 9.0);
    h.screenshot("scroll_bar");
    h.press();
    h.run(0.35);
    assert!((355.0..=360.0).contains(&position(&h)), "one page: {}", position(&h));
    assert_eq!(h.state.selected, None);
    // Held, it goes on until the indicator is under the pointer.
    h.run(8.0);
    let r = bar(&h).unwrap();
    assert!(r.expand(1.0).contains(pt(392.0, 300.0)), "{r:?}");
    h.release();
    let at = position(&h);
    // From where it was grabbed.
    h.press();
    h.move_to(pt(300.0, 310.0));
    let way = position(&h) - at;
    let expected = 10.0 / (394.0 - r.h) * (40_000.0 - 400.0);
    assert!((way - expected).abs() < 60.0, "{way} {expected}");
    h.release();
    // A key leads right to the place.
    h.input(Input::Modifiers(Modifiers::SHIFT));
    h.move_to(pt(392.0, 100.0));
    h.press();
    assert!((bar(&h).unwrap().center().y - 100.0).abs() < 1.0);
    h.release();
    // Without the pointer it goes away.
    h.move_to(pt(200.0, 100.0));
    h.run(2.0);
    assert_eq!(bar(&h), None);
}

// ---- pulling down to refresh -------------------------------------------------

#[derive(Default)]
struct News {
    items: Vec<u32>,
    loading: bool,
    asked: usize,
}
fn ask(s: &mut News, _: &mut Cx) {
    (s.loading, s.asked) = (true, s.asked + 1);
}
/// The same content as a scroll view, a list, and a page with a title above a list.
fn news(kind: usize, n: u32) -> Harness<News> {
    let s = News { items: (0..n).collect(), ..News::default() };
    let mut h = Harness::with_size(s, 300.0, 500.0, move |s: &News, _| {
        let row = |s: &News, i: usize| button(format!("story {}", s.items[i])).fill_width().height(50.0);
        let list = lazy_list(s.items.len(), row).row_key(|s: &News, i| s.items[i]);
        match kind {
            0 => {
                let rows: Vec<_> = (0..s.items.len()).map(|i| row(s, i)).collect();
                scroll(column(rows).gap(0.0)).on_refresh(s.loading, ask).fill().el()
            }
            1 => list.on_refresh(s.loading, ask).fill().el(),
            _ => list_page("News", list).on_refresh(s.loading, ask).el(),
        }
    });
    h.settle();
    h
}

#[test]
fn pulling_down_refreshes_once_and_makes_room_for_a_spinner() {
    // With a few rows, which would not scroll, and with many.
    for (kind, n) in [(0, 3), (0, 40), (1, 3), (1, 40), (2, 3), (2, 40)] {
        let mut h = news(kind, n);
        let top = |h: &Harness<News>| h.get("story 0").rect.y;
        let rest = top(&h);
        let finger = |h: &mut Harness<News>, phase, y: f32| {
            h.input(Input::Touch { id: 1, phase, pos: pt(150.0, y) });
            h.step(1.0 / 120.0);
        };
        // Not far enough.
        h.swipe(pt(150.0, 120.0), pt(150.0, 200.0), 0.4);
        h.settle();
        assert_eq!((h.state.asked, top(&h)), (0, rest), "{kind} {n}");

        finger(&mut h, TouchPhase::Down, 120.0);
        let mut before = rest;
        for i in 0..80 {
            finger(&mut h, TouchPhase::Move, 120.0 + i as f32 * 3.0);
            let now = top(&h);
            assert!((-0.1..4.0).contains(&(now - before)), "{kind} {n}: {before} to {now} is not smooth");
            before = now;
        }
        assert_eq!((h.state.asked, h.state.loading), (1, true), "{kind} {n}");
        finger(&mut h, TouchPhase::Up, 357.0);
        h.run(1.5);
        assert_eq!(top(&h), rest + 52.0, "{kind} {n}: it waits below the spinner");
        // The new rows arrive.
        h.update(|s| s.loading = false);
        assert!(top(&h) > rest + 40.0, "{kind} {n}: it goes back softly");
        h.settle();
        assert_eq!((top(&h), h.state.asked), (rest, 1), "{kind} {n}");
    }
}

#[test]
fn refreshing_does_not_move_what_is_being_read() {
    for kind in 0..3 {
        let mut h = news(kind, 60);
        h.wheel(pt(150.0, 250.0), -600.0);
        h.settle();
        let y = h.get("story 15").rect.y;
        for loading in [true, false] {
            h.update(|s| s.loading = loading);
            assert_eq!(h.get("story 15").rect.y, y, "{kind}");
            h.settle();
            assert_eq!(h.get("story 15").rect.y, y, "{kind}");
        }
    }
}

#[test]
fn a_spinner_appears_while_pulling() {
    let mut h = news(2, 40);
    h.input(Input::Touch { id: 1, phase: TouchPhase::Down, pos: pt(150.0, 150.0) });
    for i in 0..30 {
        h.input(Input::Touch { id: 1, phase: TouchPhase::Move, pos: pt(150.0, 150.0 + i as f32 * 3.0) });
        h.step(1.0 / 120.0);
    }
    h.screenshot("refresh_pulling");
    for i in 30..90 {
        h.input(Input::Touch { id: 1, phase: TouchPhase::Move, pos: pt(150.0, 150.0 + i as f32 * 3.0) });
        h.step(1.0 / 120.0);
    }
    h.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: pt(150.0, 417.0) });
    h.run(1.0);
    h.screenshot("refresh_waiting");
}
