//! Switches, checkboxes, sliders, steppers, segmented controls and ratings.

use accesskit::{Action, ActionData, Role, Toggled};
use liquid_rust::*;

#[allow(dead_code)]
#[path = "../examples/controls.rs"]
mod example;

#[derive(Default)]
struct S {
    on: bool,
    pick: usize,
    v: f32,
    n: i32,
    range: (f32, f32),
    changes: usize,
    commits: Vec<f32>,
    hidden: bool,
}

fn harness(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    Harness::with_size(S::default(), 400.0, 300.0, view)
}
/// Presses a key and waits for the interface to come to rest.
fn key(h: &mut Harness<S>, k: NamedKey) {
    h.key(k);
    h.settle();
}
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.03
}

// ---- toggle ------------------------------------------------------------------

fn switch() -> Harness<S> {
    harness(|s, _| toggle("Wi-Fi", bind!(s.on)).hide_label().padding(20.0).position_in(Align::Start, Align::Start))
}

#[test]
fn a_switch_flips_by_click_key_and_screen_reader() {
    let mut h = switch();
    assert_eq!(h.get("Wi-Fi").role, Role::Switch);
    h.click_label("Wi-Fi");
    assert!(h.state.on);
    assert_eq!(h.get("Wi-Fi").node.toggled(), Some(Toggled::True));
    h.key(NamedKey::Tab);
    key(&mut h, NamedKey::Space);
    assert!(!h.state.on);
    h.access("Wi-Fi", Action::Click, None);
    assert!(h.state.on);
}

#[test]
fn a_switch_can_be_dragged_and_changes_only_past_the_middle() {
    let mut h = switch();
    let r = h.get("Wi-Fi").rect;
    let (l, c) = (pt(r.x + 14.0, r.center().y), r.center().y);
    h.drag(l, pt(l.x + 5.0, c));
    assert!(!h.state.on, "a short drag falls back");
    h.drag(l, pt(l.x + 60.0, c + 40.0));
    assert!(h.state.on, "the pointer may leave the switch while dragging");
    h.drag(pt(r.right() - 14.0, c), pt(r.x - 50.0, c));
    assert!(!h.state.on);
    h.drag(l, pt(l.x, c + 60.0));
    assert!(!h.state.on, "releasing a click elsewhere cancels it");
}

#[test]
fn a_finger_scrolls_past_a_switch_without_flipping_it() {
    let mut h = harness(|s, _| {
        scroll(column((toggle("Wi-Fi", bind!(s.on)), slider(0.0..=1.0, bind!(s.v)).label("Volume"), gap(900.0)))).el()
    });
    for label in ["Wi-Fi", "Volume"] {
        let from = h.get(label).rect.center();
        h.swipe(from, pt(from.x + 3.0, from.y - 60.0), 0.2);
        h.settle();
        h.wheel(pt(200.0, 150.0), 500.0);
    }
    assert!(!h.state.on);
    assert_eq!(h.state.v, 0.0, "nor does it move a slider");
    let r = h.get("Volume").rect;
    h.swipe(pt(r.x + 10.0, r.center().y), pt(r.center().x, r.center().y + 40.0), 0.2);
    h.settle();
    assert!(near(h.state.v, 0.5), "but sideways it does: {}", h.state.v);
}

#[test]
fn the_app_decides_whether_a_switch_flips() {
    let mut h = harness(|_, _| {
        column((
            toggle("Refused", false).on_change(|s: &mut S, _, _| s.changes += 1),
            toggle("Fixed", true),
            toggle("Off limits", bind_nothing()).disabled(true),
        ))
        .el()
    });
    h.click_label("Refused");
    assert_eq!(h.state.changes, 1);
    assert_eq!(h.get("Refused").node.toggled(), Some(Toggled::False));
    h.click_label("Fixed");
    h.click_label("Off limits");
    assert_eq!(h.state.changes, 1);
}
fn bind_nothing() -> Binding<S, bool> {
    Binding::new(false, |s: &mut S, _, _| s.changes += 100)
}

#[test]
fn the_knob_becomes_glass_while_pressed() {
    let mut h = harness(|_, _| toggle("Wi-Fi", true).hide_label().position_in(Align::Start, Align::Start));
    let r = h.get("Wi-Fi").rect;
    let knob = pt(r.right() - 16.0, r.center().y);
    let color = |h: &mut Harness<S>| h.render().get(knob.x as u32, knob.y as u32);
    let [red, ..] = color(&mut h);
    assert!(red > 250, "white at rest");
    h.move_to(knob);
    h.press();
    h.run(0.5);
    let [red, _, blue, _] = color(&mut h);
    assert!(blue > 230 && red < 120, "the track shows through");
}

// ---- checkbox and radio ------------------------------------------------------

#[test]
fn a_mixed_checkbox_turns_on() {
    let mut h = harness(|s, _| {
        column((
            checkbox("All", bind!(s.on)).mixed(s.n == 1).on_change(|s, _, _| {
                s.n = 0;
                s.changes += 1;
            }),
            checkbox("Bare", false).hide_label(),
        ))
        .el()
    });
    h.state.n = 1;
    h.resize(401.0, 300.0);
    assert_eq!(h.get("All").node.toggled(), Some(Toggled::Mixed));
    h.click_label("All");
    assert!(h.state.on);
    assert_eq!(h.get("All").node.toggled(), Some(Toggled::True));
    h.click_label("All");
    assert!(!h.state.on, "the label belongs to the click area");
    assert_eq!(h.state.changes, 2, "on_change runs in addition to the binding");
    assert!(h.get("Bare").rect.w < 20.0);
}

#[test]
fn radio_buttons_are_one_tab_stop_with_arrow_keys() {
    let mut h = harness(|s, _| {
        column((
            radio_group([(0usize, "Small"), (1, "Medium"), (2, "Large")], bind!(s.pick)).label("Size"),
            button("After"),
        ))
        .el()
    });
    assert_eq!(h.get("Size").role, Role::RadioGroup);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Small");
    key(&mut h, NamedKey::ArrowDown);
    assert_eq!((h.state.pick, h.focused().unwrap().label), (1, "Medium".into()));
    key(&mut h, NamedKey::ArrowDown);
    key(&mut h, NamedKey::ArrowDown);
    assert_eq!((h.state.pick, h.focused().unwrap().label), (0, "Small".into()), "wraps around");
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "After");
    h.click_label("Large");
    assert_eq!(h.state.pick, 2);
    h.access("Medium", Action::Click, None);
    assert_eq!(h.state.pick, 1);
}

// ---- sliders -----------------------------------------------------------------

fn volume() -> Harness<S> {
    harness(|s, _| {
        slider(0.0..=1.0, bind!(s.v))
            .label("Volume")
            .on_change(|s, _, _| s.changes += 1)
            .on_commit(|s, v, _| s.commits.push(v))
            .width(228.0)
            .position_in(Align::Start, Align::Start)
    })
}

#[test]
fn a_slider_jumps_to_the_pointer_and_follows_it() {
    let mut h = volume();
    let r = h.get("Volume").rect;
    let y = r.center().y;
    h.move_to(pt(r.center().x, y));
    h.press();
    assert!(near(h.state.v, 0.5), "changes as soon as the track is pressed");
    h.move_to(pt(r.right() + 300.0, y + 100.0));
    assert_eq!(h.state.v, 1.0);
    assert!(h.state.commits.is_empty());
    h.release();
    h.settle();
    assert_eq!(h.state.commits, [1.0]);
    assert!(h.state.changes >= 2);
    // Grabbing the thumb off its middle must not make it jump.
    let changes = h.state.changes;
    h.click(pt(r.right() - 22.0, y));
    assert_eq!((h.state.v, h.state.changes), (1.0, changes));
}

#[test]
fn a_slider_works_with_keys_and_screen_readers() {
    let mut h = volume();
    h.key(NamedKey::Tab);
    key(&mut h, NamedKey::End);
    assert_eq!(h.state.v, 1.0);
    key(&mut h, NamedKey::ArrowLeft);
    assert!(near(h.state.v, 0.95));
    key(&mut h, NamedKey::PageDown);
    assert!(near(h.state.v, 0.75));
    key(&mut h, NamedKey::Home);
    key(&mut h, NamedKey::ArrowDown);
    assert_eq!(h.state.v, 0.0);
    assert_eq!(h.state.commits.len(), 5, "every key press is a decision");

    h.access("Volume", Action::Increment, None);
    assert!(near(h.state.v, 0.05));
    h.access("Volume", Action::SetValue, Some(ActionData::NumericValue(0.4)));
    assert_eq!(h.state.v, 0.4);
    h.access("Volume", Action::SetValue, Some(ActionData::Value("loud".into())));
    h.access("Volume", Action::SetValue, Some(ActionData::Value("NaN".into())));
    assert_eq!(h.state.v, 0.4);
    let n = h.get("Volume").node;
    assert_eq!((n.role(), n.min_numeric_value(), n.max_numeric_value()), (Role::Slider, Some(0.0), Some(1.0)));
    assert_eq!(n.value(), Some("0.40"));
}

#[test]
fn steps_give_round_numbers() {
    let mut h = harness(|s, _| {
        column((
            slider(-3..=10, bind!(s.n)).step(5).ticks(4).label("Whole").format(|n| format!("{n} points")),
            slider(0.0..=1.0, bind!(s.v)).step(0.1).label("Tenths"),
        ))
        .el()
    });
    let r = h.get("Whole").rect;
    h.click(pt(r.center().x, r.center().y));
    assert_eq!(h.state.n, 2);
    h.click(pt(r.right() - 1.0, r.center().y));
    assert_eq!(h.state.n, 10, "the end can be reached although it is not a multiple");
    assert_eq!(h.get("Whole").value.as_deref(), Some("10 points"));
    for _ in 0..3 {
        h.access("Tenths", Action::Increment, None);
    }
    assert_eq!(h.state.v, 0.3);
}

#[test]
fn a_vertical_slider_grows_upwards() {
    let mut h = harness(|s, _| {
        slider(0.0..=1.0, bind!(s.v)).label("Bass").vertical().height(200.0).position_in(Align::Start, Align::Start)
    });
    let r = h.get("Bass").rect;
    assert!(r.h == 200.0 && r.w < 40.0);
    h.click(pt(r.center().x, r.y + 60.0));
    assert!(h.state.v > 0.7);
    h.drag(pt(r.center().x, r.y + 60.0), pt(r.center().x, r.bottom() + 50.0));
    assert_eq!(h.state.v, 0.0);
}

#[test]
#[allow(clippy::reversed_empty_ranges)]
fn odd_ranges_and_values_do_no_harm() {
    let mut h = harness(|s, _| {
        column((
            slider(1.0..=0.0, bind!(s.v)).label("Reversed"),
            slider(f32::NAN..=f32::INFINITY, f32::NAN).on_change(|s: &mut S, v, _| s.v = v).label("NaN"),
            slider(5..=5, bind!(s.n)).ticks(3).label("Empty"),
            slider(0.0..=1.0, bind!(s.v)).step(f32::NAN).ticks(100_000).width(3.0),
            range_slider(0.0..=1.0, (f32::NAN, -7.0)).label("Range"),
            stepper(9..=1, bind!(s.n)).label("Stepper").show_value(),
            rating(f32::NAN).stars(0),
        ))
        .el()
    });
    for label in ["Reversed", "NaN", "Empty", "Range, minimum", "Stepper"] {
        let r = h.get(label).rect;
        h.drag(r.center(), pt(r.right(), r.center().y));
        h.drag(r.center(), pt(r.x, r.center().y));
        assert!(h.state.v.is_finite());
    }
    for _ in 0..8 {
        h.key(NamedKey::Tab);
        for k in [NamedKey::ArrowUp, NamedKey::PageDown, NamedKey::End, NamedKey::Home] {
            key(&mut h, k);
        }
    }
    h.render();
}

#[test]
fn range_thumbs_stop_at_each_other() {
    let mut h = harness(|s, _| range_slider(0.0..=1.0, bind!(s.range)).label("Price").width(228.0));
    h.state.range = (0.25, 0.75);
    h.resize(401.0, 300.0);
    let (a, b) = (h.get("Price, minimum").rect.center(), h.get("Price, maximum").rect.center());
    h.drag(a, pt(b.x + 80.0, a.y));
    assert_eq!(h.state.range, (0.75, 0.75));
    // Both are at one place now. The direction of the drag picks the right one.
    h.drag(b, pt(b.x + 30.0, b.y));
    assert!(h.state.range.0 == 0.75 && h.state.range.1 > 0.85, "{:?}", h.state.range);
    h.state.range = (1.0, 1.0);
    h.resize(400.0, 300.0);
    h.settle();
    let c = h.get("Price, maximum").rect.center();
    h.drag(c, pt(c.x - 100.0, c.y));
    assert!(near(h.state.range.0, 0.5) && h.state.range.1 == 1.0, "{:?}", h.state.range);

    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Price, maximum", "the click left the focus on the lower thumb");
    key(&mut h, NamedKey::Home);
    assert_eq!(h.state.range.1, h.state.range.0);
}

// ---- stepper -----------------------------------------------------------------

fn guests() -> Harness<S> {
    harness(|s, _| {
        let steps = stepper(0..=40, bind!(s.n)).label("Guests").show_value();
        (!s.hidden).then_some(steps).position_in(Align::Start, Align::Start)
    })
}

#[test]
fn a_stepper_steps_and_repeats_while_held() {
    let mut h = guests();
    let r = h.get("Guests").rect;
    let (minus, plus) = (pt(r.x + 10.0, r.center().y), pt(r.right() - 10.0, r.center().y));
    h.click(minus);
    assert_eq!(h.state.n, 0, "stays in range");
    h.click(plus);
    assert_eq!(h.state.n, 1);
    assert_eq!(h.get("Guests").value.as_deref(), Some("1"));

    h.press();
    h.run(1.2);
    let n = h.state.n;
    assert!(n > 4, "{n}");
    h.move_to(pt(300.0, 200.0));
    h.run(0.5);
    assert_eq!(h.state.n, n, "pauses while the pointer is elsewhere");
    h.release();
    h.run(0.5);
    assert_eq!(h.state.n, n);

    h.move_to(plus);
    h.press();
    h.run(6.0);
    assert_eq!(h.state.n, 40, "stops at the end of the range");
    h.release();
    h.settle();
    assert_eq!(h.state.n, 40);
}

#[test]
fn a_stepper_stops_when_it_goes_away() {
    let mut h = guests();
    let r = h.get("Guests").rect;
    h.move_to(pt(r.right() - 10.0, r.center().y));
    h.press();
    h.run(0.6);
    h.state.hidden = true;
    h.resize(401.0, 300.0);
    let n = h.state.n;
    h.run(1.0);
    assert_eq!(h.state.n, n);
}

#[test]
fn a_stepper_works_with_keys() {
    let mut h = guests();
    h.key(NamedKey::Tab);
    key(&mut h, NamedKey::ArrowUp);
    key(&mut h, NamedKey::PageUp);
    assert_eq!(h.state.n, 5);
    key(&mut h, NamedKey::End);
    assert_eq!(h.state.n, 40);
    assert_eq!(h.focused().unwrap().role, Role::SpinButton);
}

// ---- segmented ---------------------------------------------------------------

const PERIODS: [(usize, &str); 3] = [(0, "Day"), (1, "Week"), (2, "A longer month")];

#[test]
fn segments_are_equal_and_can_be_clicked_dragged_and_reached_by_key() {
    let mut h = harness(|s, _| segmented(PERIODS, bind!(s.pick)).label("Period").fill_width());
    let at = |h: &Harness<S>, l: &str| h.get(l).rect;
    let (day, week, month) = (at(&h, "Day"), at(&h, "Week"), at(&h, "A longer month"));
    assert!((day.w - week.w).abs() < 0.1 && (week.w - month.w).abs() < 0.1);
    assert!((month.right() - 400.0).abs() < 0.1);
    h.click_label("Week");
    assert_eq!(h.state.pick, 1);
    h.drag(week.center(), month.center());
    assert_eq!(h.state.pick, 2);
    h.move_to(month.center());
    h.press();
    h.move_to(day.center());
    assert_eq!(h.state.pick, 2, "decided when released");
    h.release();
    h.settle();
    assert_eq!(h.state.pick, 0);

    h.key(NamedKey::Tab);
    key(&mut h, NamedKey::ArrowRight);
    assert_eq!((h.state.pick, h.focused().unwrap().label), (1, "Week".into()));
    key(&mut h, NamedKey::End);
    key(&mut h, NamedKey::ArrowRight);
    assert_eq!(h.state.pick, 2, "does not wrap around");
    h.access("Day", Action::Click, None);
    assert_eq!(h.state.pick, 0);
    assert_eq!(h.get("Day").node.toggled(), Some(Toggled::True));
}

#[test]
fn segmented_controls_cope_with_no_selection_and_no_options() {
    let mut h = harness(|s, _| {
        column((
            segmented([(1usize, icons::LIST, "List"), (2, icons::MAP, "Map")], bind!(s.pick)).icons_only(),
            segmented(Vec::<(usize, &str)>::new(), 0).label("Nothing"),
            segmented([(0usize, "Only")], 0).label("One"),
            segmented([(0usize, "Long name"), (1, "Another long name")], 1).width(12.0),
            radio_group(Vec::<(usize, String)>::new(), 0),
        ))
        .el()
    });
    h.render();
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "List", "the first option can be reached");
    key(&mut h, NamedKey::Space);
    assert_eq!(h.state.pick, 1);
    h.click_label("Map");
    h.click_label("Only");
    assert_eq!(h.state.pick, 2);
    h.click(h.get("Nothing").rect.center());
}

// ---- rating ------------------------------------------------------------------

#[test]
fn stars_can_be_clicked_dragged_and_cleared() {
    let mut h = harness(|s, _| {
        column((rating(bind!(s.v)).half_steps().label("Score"), rating(3.7).label("Average"))).items(Align::Start).el()
    });
    let r = h.get("Score").rect;
    let star = |x: f32| pt(r.x + r.w / 5.0 * x, r.center().y);
    h.click(star(3.7));
    assert_eq!(h.state.v, 4.0);
    h.click(star(3.2));
    assert_eq!(h.state.v, 3.5);
    assert_eq!(h.get("Score").value.as_deref(), Some("3.5 of 5 stars"));
    h.click(star(3.2));
    assert_eq!(h.state.v, 0.0, "the same score again clears it");
    h.drag(star(0.7), star(4.8));
    assert_eq!(h.state.v, 5.0);
    h.drag(star(4.8), star(-1.0));
    assert_eq!(h.state.v, 0.0);
    h.access("Score", Action::Increment, None);
    assert_eq!(h.state.v, 0.5);

    assert_eq!(h.get("Average").value.as_deref(), Some("3.7 of 5 stars"));
    assert!(h.get("Average").node.is_read_only());
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Score", "a plain display is not a tab stop");
}

// ---- all together ------------------------------------------------------------

#[test]
fn the_example_works_in_light_and_dark() {
    for dark in [false, true] {
        let mut h = Harness::with_size(example::Home::default(), 760.0, 600.0, example::view).scale(2.0);
        if dark {
            h = h.dark();
        }
        let name = if dark { "dark" } else { "light" };
        h.screenshot(&format!("controls-{name}"));
        h.click_label("Shelf");
        h.click_label("Kitchen");
        assert_eq!(h.get("Kitchen").node.toggled(), Some(Toggled::True));
        let volume = h.get("Volume").rect.center();
        h.move_to(volume);
        h.press();
        h.run(0.5);
        h.screenshot(&format!("controls-{name}-held"));
        h.release();
        h.settle();
    }
}

#[test]
fn nothing_moves_with_reduced_motion() {
    let mut h = switch();
    h.settings(Settings {
        reduce_motion: true,
        reduce_transparency: true,
        increase_contrast: true,
        ..Default::default()
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::Space);
    assert!(h.state.on && !h.is_animating());
    h.render();
}

#[test]
fn tab_goes_on_from_what_has_become_unavailable() {
    let mut h = Harness::new(false, |busy: &bool, _| {
        column((
            button("One").on_press(|_, _| {}),
            button("Send").on_press(|busy: &mut bool, _| *busy = true).disabled(*busy),
            button("Three").on_press(|_, _| {}),
        ))
        .el()
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    h.key(NamedKey::Space);
    h.settle();
    assert!(h.state);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "Three");
}

#[test]
fn a_finger_that_just_misses_a_small_control_still_presses_it() {
    #[derive(Default)]
    struct App(Vec<&'static str>, bool);
    let mut h = Harness::with_size(App::default(), 300.0, 300.0, |app: &App, _| {
        let small = |name: &'static str| {
            button(name).on_press(move |app: &mut App, _| app.0.push(name)).control_size(ControlSize::Small)
        };
        let page = column((row((small("A"), small("B"))).gap(8.0), toggle("Sound", bind!(app.1)).hide_label()));
        page.gap(60.0).padding(40.0)
    });
    let tap = |h: &mut Harness<App>, p: Point| {
        h.run(1.0);
        h.swipe(p, p, 0.05);
        h.settle();
    };
    let (left, right) = (h.get("A").rect, h.get("B").rect);
    assert!(left.h < 40.0 && left.w < 36.0, "{left:?}");
    let above = (44.0 - left.h) / 2.0;
    tap(&mut h, pt(left.center().x, left.y - above + 0.5));
    tap(&mut h, pt(left.center().x, left.y - above - 1.0));
    assert_eq!(h.state.0, ["A"], "as far as a fingertip reaches, and no further");
    // Between two of them the nearer one is meant.
    tap(&mut h, pt(right.x - 3.0, right.y + 3.0));
    assert_eq!(h.state.0, ["A", "B"]);
    // A pointer is exact.
    h.click(pt(left.center().x, left.y - 3.0));
    assert_eq!(h.state.0.len(), 2);
    let sound = h.get("Sound").rect;
    tap(&mut h, pt(sound.center().x, sound.bottom() + 4.0));
    assert!(h.state.1);
}
