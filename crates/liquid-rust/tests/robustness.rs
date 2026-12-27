//! Unusual input, sizes and timing that real windows produce.

use liquid_rust::*;

fn page(n: usize) -> Vec<El<i32>> {
    (0..n).map(|i| text("row").access_label(format!("row {i}")).height(30.0)).collect()
}
fn press(h: &mut Harness<i32>, button: PointerButton, pressed: bool) {
    h.input(Input::PointerButton { button, pressed });
}

#[test]
fn a_second_button_does_not_end_a_press() {
    let mut h = Harness::with_size(0, 300.0, 200.0, |_, _| button("Add").on_press(|n: &mut i32, _| *n += 1).el());
    h.move_to(h.get("Add").rect.center());
    press(&mut h, PointerButton::Primary, true);
    press(&mut h, PointerButton::Secondary, true);
    press(&mut h, PointerButton::Secondary, false);
    assert_eq!(h.state, 0, "the primary button is still down");
    press(&mut h, PointerButton::Primary, false);
    assert_eq!(h.state, 1);
}

#[test]
fn a_press_that_was_interrupted_by_disabling_is_forgotten() {
    let mut h = Harness::with_size(0, 300.0, 200.0, |n: &i32, _| {
        column((
            button("Add").on_press(|n: &mut i32, _| *n += 100),
            text("tap").access_label("tap").on_tap(|n: &mut i32, _| *n += 100),
        ))
        .disabled(*n == 1)
    });
    for label in ["Add", "tap"] {
        h.state = 0;
        h.input(Input::WindowActive(true));
        let p = h.get(label).rect.center();
        h.move_to(p);
        h.press();
        h.state = 1;
        h.input(Input::WindowActive(true));
        h.release();
        h.state = 0;
        h.input(Input::WindowActive(true));
        // A press that starts elsewhere must not activate it.
        h.move_to(pt(290.0, 190.0));
        h.press();
        h.move_to(p);
        h.release();
        assert_eq!(h.state, 0, "{label}");
    }
}

#[test]
fn a_released_lock_lets_touches_scroll_again() {
    /// Claims the pointer, then lets go of it.
    struct Fickle;
    impl_view!(Fickle for i32);
    impl Widget<i32> for Fickle {
        type State = ();
        fn layout(&mut self, _: &mut (), _: &mut LayoutCx<i32>, c: Constraints) -> Size {
            c.clamp(size(200.0, 60.0))
        }
        fn event(&mut self, _: &mut (), cx: &mut EventCx<i32>, e: &Event) {
            match e {
                Event::PointerDown(_) => cx.lock_pointer(),
                Event::PointerMove(_) => cx.release_pointer(),
                _ => {}
            }
        }
        fn hit_test(&self) -> bool {
            true
        }
    }
    let mut h = Harness::with_size(0, 200.0, 200.0, |_, _| scroll(column((Fickle, column(page(40))))).el());
    h.swipe(pt(20.0, 30.0), pt(24.0, 30.0), 0.05);
    let y = h.get("row 3").rect.y;
    h.swipe(pt(20.0, 180.0), pt(20.0, 80.0), 0.2);
    assert!(h.get("row 3").rect.y < y - 50.0);
}

#[test]
fn a_page_scrolls_with_the_finger_on_a_sideways_scroller() {
    let view = |_: &i32, _: &ViewCx| {
        let cards: Vec<_> = (0..20).map(|i| text("c").access_label(format!("card {i}")).size(100.0, 100.0)).collect();
        scroll(column((scroll(row(cards)).horizontal(), column(page(40))))).el()
    };
    let mut h = Harness::with_size(0, 300.0, 300.0, view);
    let (x, y) = (h.get("card 1").rect.x, h.get("row 0").rect.y);
    h.swipe(pt(150.0, 90.0), pt(154.0, 10.0), 0.1);
    let after = h.get("row 0").rect.y;
    assert!(after < y - 50.0, "the page follows the finger: {after}");
    h.settle();
    assert!(h.get("row 0").rect.y < after - 20.0, "and coasts");
    assert_eq!(h.get("card 1").rect.x, x);

    let mut h = Harness::with_size(0, 300.0, 300.0, view);
    h.swipe(pt(250.0, 50.0), pt(150.0, 58.0), 0.1);
    h.settle();
    assert!(h.get("card 1").rect.x < x - 80.0, "sideways swipes still turn the cards");
    assert_eq!(h.get("row 0").rect.y, y);

    // Trackpads announce a gesture before it has a direction.
    let mut h = Harness::with_size(0, 300.0, 300.0, view);
    h.move_to(pt(150.0, 50.0));
    let wheel = |dx, dy, phase| Input::Wheel { delta: pt(dx, dy), precise: true, phase };
    h.input(wheel(0.0, 0.0, WheelPhase::Began));
    for _ in 0..5 {
        h.run(0.016);
        h.input(wheel(1.0, -10.0, WheelPhase::Moved));
    }
    h.run(0.2);
    h.input(wheel(0.0, 0.0, WheelPhase::Ended));
    h.settle();
    assert_eq!((h.get("card 1").rect.x, h.get("row 0").rect.y), (x, y - 50.0));
}

#[test]
fn a_scroll_gesture_ends_where_it_began() {
    let view = |_: &i32, _: &ViewCx| {
        row((
            scroll(column(page(40))).el().width(100.0),
            scroll(column((0..40).map(|i| text(format!("other {i}")).height(30.0)).collect::<Vec<_>>())),
        ))
        .items(Align::Stretch)
        .fill()
    };
    let mut h = Harness::with_size(0, 300.0, 300.0, view);
    let y = h.get("row 0").rect.y;
    let wheel = |dy, phase| Input::Wheel { delta: pt(0.0, dy), precise: true, phase };
    h.move_to(pt(50.0, 50.0));
    h.input(wheel(0.0, WheelPhase::Began));
    // Pulls past the start.
    h.input(wheel(60.0, WheelPhase::Moved));
    assert!(h.get("row 0").rect.y > y);
    h.move_to(pt(200.0, 50.0));
    h.run(0.2);
    h.input(wheel(0.0, WheelPhase::Ended));
    h.settle();
    assert_eq!(h.get("row 0").rect.y, y, "springs back although the pointer has left");
}

#[test]
fn hover_follows_content_that_scrolls_under_the_pointer() {
    let mut h = Harness::with_size(String::new(), 200.0, 200.0, |_: &String, _| {
        scroll(
            column(
                (0..40)
                    .map(|i| {
                        text("row").height(30.0).on_hover(move |s: &mut String, on, _| {
                            if on {
                                *s = format!("row {i}");
                            }
                        })
                    })
                    .collect::<Vec<_>>(),
            )
            .gap(0.0)
            .items(Align::Stretch),
        )
        .el()
    });
    h.wheel(pt(10.0, 15.0), -90.0);
    assert_eq!(h.state, "row 3");
}

#[test]
fn elements_with_equal_keys_stay_apart() {
    let mut h = Harness::with_size(0, 300.0, 200.0, |_, _| {
        column(
            (0..3)
                .map(|i| button(format!("b{i}")).on_press(move |n: &mut i32, _| *n = i).key("same"))
                .collect::<Vec<_>>(),
        )
        .el()
    });
    let mut ids: Vec<_> = h.nodes().iter().map(|n| n.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), h.nodes().len(), "assistive technology rejects a tree with the same element twice");
    h.click_label("b2");
    assert_eq!(h.state, 2);
    h.move_to(pt(290.0, 190.0));
    let keys = |h: &Harness<i32>| h.nodes().iter().map(|n| (n.id, n.label.clone())).collect::<Vec<_>>();
    let before = keys(&h);
    h.input(Input::WindowActive(true));
    assert_eq!(keys(&h), before);
}

#[test]
fn a_key_that_everything_shares_does_not_take_for_ever() {
    // With each looking through all the keys that others got before, this would take minutes.
    let start = std::time::Instant::now();
    let mut h = Harness::with_size(40_000, 300.0, 200.0, |n: &i32, _| {
        column((0..*n).map(|_| gap(1.0).key("same")).collect::<Vec<_>>()).el()
    });
    h.update(|n| *n += 1);
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn a_link_may_go_on_for_thousands_of_lines() {
    // With each line looking through all others, this would take minutes.
    let start = std::time::Instant::now();
    let long = "line\n".repeat(10_000);
    let mut h = Harness::with_size(0, 300.0, 200.0, move |_: &i32, _| {
        let link = text(&long).highlights(std::iter::once(0..long.len())).link(0..long.len(), |n: &mut i32, _| *n += 1);
        scroll(link).el()
    });
    h.click(pt(12.0, 100.0));
    assert_eq!(h.state, 1);
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

#[test]
fn shortcuts_with_symbols_work_where_they_need_shift() {
    let mut h = Harness::with_size(0, 300.0, 200.0, |_, _| {
        text("x").shortcut("cmd+plus", |n: &mut i32, _| *n += 1).shortcut("cmd+s", |n: &mut i32, _| *n += 100)
    });
    let mut key = |k: &str, shift| {
        let mods = Modifiers { shift, ..Modifiers::COMMAND };
        let event = KeyEvent { key: Key::Character(k.into()), text: None, mods, repeat: false };
        h.input(Input::Key { event, pressed: true });
        h.state
    };
    assert_eq!(key("+", true), 1, "US keyboards");
    assert_eq!(key("+", false), 2, "German keyboards and number pads");
    assert_eq!(key("S", true), 2, "letters tell the difference");
}

#[test]
fn odd_window_sizes_are_harmless() {
    let mut h = Harness::with_size(0, 300.0, 200.0, |_, _| {
        layers((
            scroll(column(page(20))),
            row((button("A"), spacer(), text("some text that wraps"))).glass(12.0),
            text("sheet").sheet(true, |_: &mut i32, _| {}, || text("content").el()),
            text("pop").popover(true, |_: &mut i32, _| {}, || text("content").el()),
        ))
    });
    for (w, hh, k) in [
        (0.0, 0.0, 1.0),
        (0.4, 0.4, 1.0),
        (1.0, 3000.0, 1.0),
        (3000.0, 1.0, 1.25),
        (7.0, 9.0, 3.0),
        (300.0, 200.0, 0.5),
    ] {
        h = h.scale(k);
        h.resize(w, hh);
        h.click(pt(w / 2.0, hh / 2.0));
        h.wheel(pt(1.0, 1.0), -30.0);
        h.render();
    }
}

/// What a division by zero leaves behind must not reach the places of other elements, which
/// screen readers and automatic tests are told about too.
#[test]
fn sizes_that_make_no_sense_do_not_spread() {
    type Make = fn(f32) -> El<()>;
    fn item() -> El<()> {
        button("Item").el()
    }
    let views: [(&str, Make); 14] = [
        ("gap", |v| column((item(), item(), item())).gap(v).el()),
        ("gap()", |v| scroll(column((item(), gap(v), item()))).el()),
        ("flex", |v| row((item().flex(v), item().flex(v))).el()),
        ("padding", |v| column((item().padding(v), item())).el()),
        ("offset", |v| item().offset(v, v)),
        ("grid", |v| grid(80.0, v, [item(), item(), item()])),
        ("columns", |v| scroll(grid_columns(2, v, [item(), item(), item()])).el()),
        ("masonry", |v| scroll(masonry(90.0, v, [item(), item(), item()])).el()),
        ("wrapping", |v| wrap_row(v, [item(), item(), item()])),
        ("inset", |v| scroll(column((item(), item()))).content_inset(v).el()),
        ("rows", move |v| {
            let row = move |_: &(), i| text(format!("{i}")).height(if i % 3 == 0 { v } else { 20.0 });
            lazy_list(1000, row).content_inset(v).el()
        }),
        ("card", |v| column((card(item()).padding(v), avatar("Ada").size(v), icon(icons::HEART).size(v))).el()),
        ("table", |v| table([table_column("A", |_: &(), i| text(format!("{i}"))).width(v)], 50).el()),
        ("sheet", |v| item().sheet(true, |_: &mut (), _| {}, move || sheet(text("inside")).width(v).inset(v))),
    ];
    for (name, make) in views {
        for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, f32::MIN] {
            let mut h = Harness::with_size((), 400.0, 300.0, move |_, _| make(v));
            h.settle();
            h.wheel(pt(200.0, 100.0), -50.0);
            h.key(NamedKey::Tab);
            h.settle();
            let mut places: Vec<_> = h.nodes().into_iter().map(|n| (n.label, n.rect)).collect();
            places.extend(h.drawn().into_iter().map(|d| (d.kind.to_string(), d.rect)));
            for (what, r) in places {
                assert!([r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()), "{name} of {v}: {what:?} is at {r:?}");
            }
        }
    }
}

#[test]
fn counts_and_times_beyond_all_reason_do_not_hang() {
    use std::time::Duration;
    let mut h = Harness::with_size((0, Duration::MAX, 0.0), 400.0, 600.0, |app: &(usize, Duration, f32), _| {
        column((
            wheel_picker(["a", "b", "c"], bind!(app.0)).rows(usize::MAX).looping().label("Letter"),
            duration_wheel(bind!(app.1)).max_hours(usize::MAX),
            rating(bind!(app.2)).stars(usize::MAX),
            skeleton_text(usize::MAX),
            lazy_list(usize::MAX, |_: &(usize, Duration, f32), i| text(format!("{i}"))).height(100.0),
        ))
        .el()
    });
    h.click_label("Letter");
    for k in [NamedKey::PageDown, NamedKey::PageDown, NamedKey::End, NamedKey::PageUp] {
        h.key(k);
        h.settle();
    }
}

#[test]
fn degenerate_drawing_does_not_crash() {
    struct Odd;
    impl_view!(Odd for i32);
    impl Widget<i32> for Odd {
        type State = ();
        fn paint(&mut self, _: &mut (), cx: &mut PaintCx<i32>) {
            let r = rect(10.0, 10.0, 50.0, 50.0);
            let l = cx.text("text", &TextStyle::default(), TextOptions::default());
            let bad = [0.0, -1.0, 1.0e-6, 1.0e9, f32::INFINITY, f32::NAN];
            for v in bad {
                cx.scene.push_transform(v, r.center(), Point::ZERO);
                cx.scene.text(&l, pt(1.0, 1.0), Color::BLACK);
                cx.scene.icon(icons::HEART, r, 2.0, Color::BLACK);
                cx.scene.fill(r, 4.0, Color::BLACK);
                cx.scene.pop_transform();
                let zero = cx.text("text", &TextStyle::new(v, 400.0), TextOptions::width(v));
                cx.scene.text(&zero, pt(1.0, 1.0), Color::BLACK);
                for b in [rect(v, 0.0, 10.0, 10.0), rect(0.0, 0.0, v, 10.0)] {
                    cx.scene.fill(b, v, Gradient::vertical(&[]));
                    cx.scene.stroke(b, v, v, Gradient::vertical(&[Color::BLACK]));
                    cx.scene.shadow(b, v, v, pt(v, v), Color::BLACK, true);
                    cx.scene.push_clip(b, v);
                    cx.scene.glass(Glass::new(b, v, GlassStyle::LIGHT));
                    cx.scene.edge_blur(b, Edge::Top, v, Color::BLACK);
                    cx.scene.pop_clip();
                    cx.scene.glass(Glass::new(b, v, GlassStyle::LIGHT));
                    cx.scene.edge_blur(b, Edge::Top, v, Color::BLACK);
                    cx.scene.icon(icons::HEART, b, v, Color::BLACK);
                }
                cx.scene.arc(r.center(), v, 2.0, v, v, Color::BLACK);
                cx.scene.line(pt(v, 0.0), r.center(), v, Color::BLACK);
            }
            for d in ["M0 0L1e9 1e9", "M0 0H1e30", "M-1e9 0L0 0", "M5 5"] {
                cx.scene.svg_path(&d.into(), 24.0, r, 2.0, Color::BLACK);
                cx.scene.svg_path(&d.into(), 24.0, r, 0.0, Color::BLACK);
            }
        }
    }
    let mut h = Harness::with_size(0, 100.0, 100.0, |_, _| Odd.el());
    h.render();
}

#[test]
fn a_very_large_window_can_be_drawn() {
    let mut h = Harness::with_size(0, 3840.0, 2160.0, |_, _| button("Hi").glass(9.0).center()).scale(2.0);
    let p = h.render();
    assert_eq!((p.width, p.height), (7680, 4320));
}

#[test]
fn animated_layout_runs_once_per_frame() {
    use std::{cell::Cell, rc::Rc};
    struct Growing(f32, Rc<Cell<usize>>);
    impl_view!(Growing for i32);
    impl Widget<i32> for Growing {
        type State = Animated<f32>;
        fn layout(&mut self, h: &mut Animated<f32>, cx: &mut LayoutCx<i32>, c: Constraints) -> Size {
            self.1.set(self.1.get() + 1);
            let h = cx.animate(h, self.0, Spring::SMOOTH);
            c.clamp(size(10.0, h))
        }
    }
    let count = Rc::new(Cell::new(0));
    let n = count.clone();
    let mut h =
        Harness::with_size(0, 200.0, 200.0, move |s, _| column((Growing(*s as f32, n.clone()), text("end"))).el());
    h.settle();
    h.state = 100;
    h.input(Input::WindowActive(true));
    count.set(0);
    h.run(0.1);
    assert!(h.get("end").rect.y > 10.0 && h.is_animating());
    assert_eq!(count.get(), 6);
    h.settle();
    assert_eq!(h.get("end").rect.y, 108.0);
}

#[test]
fn content_that_fits_again_comes_back() {
    let long = |_: &i32, _: &ViewCx| scroll(column(page(20))).el();
    let wheel = |h: &mut Harness<i32>, dy: f32, precise: bool, phase: WheelPhase| {
        h.input(Input::Wheel { delta: pt(0.0, dy), precise, phase });
        h.run(0.02);
    };
    // In the middle of a gesture, whose end the area then no longer cares about.
    let mut h = Harness::with_size(0, 300.0, 200.0, long);
    h.move_to(pt(100.0, 100.0));
    wheel(&mut h, 0.0, true, WheelPhase::Began);
    wheel(&mut h, -150.0, true, WheelPhase::Moved);
    assert!(h.get("row 0").rect.y < -100.0);
    h.resize(300.0, 900.0);
    wheel(&mut h, 0.0, true, WheelPhase::Ended);
    h.settle();
    assert_eq!(h.get("row 0").rect.y, 0.0);
    // While it glides to a place that is no longer there.
    for (height, last) in [(700.0, 670.0), (500.0, 470.0)] {
        let mut h = Harness::with_size(0, 300.0, 200.0, long);
        h.move_to(pt(100.0, 100.0));
        wheel(&mut h, -5000.0, false, WheelPhase::Moved);
        h.run(0.05);
        h.resize(300.0, height);
        h.settle();
        assert_eq!(h.get("row 19").rect.y, last, "in a window {height} tall");
    }
}
