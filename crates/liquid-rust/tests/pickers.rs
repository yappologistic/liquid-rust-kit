//! Dates, times, colours, drums, progress and the small display components.

use std::time::Duration;

use liquid_rust::*;

fn day(y: i32, m: u8, d: u8) -> Date {
    Date::new(y, m, d).unwrap()
}

struct Everything {
    date: Date,
    range: DateRange,
    time: Time,
    size: usize,
    length: Duration,
    color: Color,
    page: usize,
    on: bool,
}
impl Default for Everything {
    fn default() -> Self {
        Everything {
            date: day(2026, 3, 18),
            range: DateRange::new(day(2026, 3, 10), day(2026, 3, 24)),
            time: Time::hm(17, 30),
            size: 2,
            length: Duration::from_secs(5400),
            color: Color::hex(0x3E9BFF),
            page: 1,
            on: true,
        }
    }
}

/// All components at once, for looking at.
fn gallery(s: &Everything, cx: &ViewCx) -> El<Everything> {
    let k = &cx.theme.colors;
    let today = day(2026, 3, 12);
    let cal = card(calendar(bind!(s.date)).today(today).marks({
        let c = k.orange;
        move |d| (d.day() % 9 == 0).then_some(c)
    }));
    let range = card(calendar(bind!(s.range)).today(today).week_start(Weekday::Monday).min(day(2026, 2, 5)));
    let fields = column((
        row((date_picker(bind!(s.date)).label("Date").today(today), time_picker(bind!(s.time)).label("Time"))),
        row((date_picker(bind!(s.date)).numeric(), color_well(bind!(s.color)).label("Colour"), spinner())),
        row((
            time_picker(bind!(s.time)).hour12(false).seconds().control_size(ControlSize::Small),
            badge("Paid").color(k.green).subtle(),
            badge("Late").color(k.yellow).subtle(),
            badge(120),
            badge(3),
            badge_dot(),
        )),
        progress_bar(0.62).label("Uploading").value("5 of 8"),
        progress_bar(0.4).colors([k.green, k.yellow, k.red]),
        progress_bar(0.01),
        indeterminate_bar(),
        gauge(320.0, 0.0..=500.0).linear().label("Budget").format(|v| format!("${v:.0}")).show_limits(),
        row((
            progress_ring(0.3),
            progress_ring(0.7).size(56.0).show_percent(),
            progress_ring(1.0).size(56.0).colors([k.purple, k.pink]),
            progress_ring(0.8).size(56.0).colors([k.purple, k.pink]),
        ))
        .gap(14.0),
        row((
            gauge(72.0, 0.0..=100.0).label("Speed").show_limits(),
            gauge(21.5, 10.0..=30.0)
                .colors([k.blue, k.green, k.orange, k.red])
                .label("°C")
                .format(|v| format!("{v:.1}")),
        ))
        .gap(14.0),
        goal_rings([
            goal("a", 1.25, k.pink),
            goal("b", 0.8, k.green),
            goal("c", 1.0, k.cyan),
            goal("d", 0.0, k.orange),
        ]),
    ))
    .gap(14.0)
    .width(270.0);
    let img =
        Image::from_rgba(2, 2, vec![255, 90, 60, 255, 255, 200, 60, 255, 90, 60, 255, 255, 60, 200, 255, 255]).unwrap();
    let small = column((
        wrap_row(
            8.0,
            (
                chip("Music").icon(icons::HEART).selected(bind!(s.on)),
                chip("Outdoor").icon(icons::SUN).selected(false),
                chip("Remove me").on_remove("Remove", |_, _| {}),
                chip("Plain"),
            ),
        ),
        row((
            avatar("Ada Lovelace"),
            avatar("Grace Hopper").status(k.green),
            avatar("Cher").size(48.0),
            avatar(""),
            avatar("Pic").image(img.clone()),
            badge(3).over(icon_button(icons::BELL, "Alerts")),
        )),
        avatar_stack(["Ann B", "Carl D", "Eve F", "Gus H", "Ida J", "Kim L", "M N"].map(avatar)),
        card(column((
            label(icons::MAP_PIN, "Harbour house").role(TextRole::Headline).icon_color(k.red),
            label(icons::USERS, "24 guests").secondary(),
        )))
        .on_press(|_, _| {})
        .label("Venue"),
        row((kbd("cmd+shift+s"), kbd("esc"), kbd("up"), kbd("Hold A"))),
        page_dots(5, bind!(s.page)),
        page_dots(30, 12),
        row((skeleton_circle(40.0), skeleton_text(3).flex(1.0))).gap(12.0),
        image(img).aspect_ratio(16.0 / 7.0).radius(14.0),
    ))
    .gap(14.0)
    .width(290.0);
    let wheels = column((
        wheel_picker(["Tiny", "Small", "Medium", "Large", "Huge", "Enormous"], bind!(s.size)).label("Size"),
        time_wheel(bind!(s.time)),
        duration_wheel(bind!(s.length)).minute_step(5),
        wheel_picker(["Only"], 0),
    ))
    .gap(14.0);
    let left = column((cal, range)).gap(16.0);
    let far = column((
        card(color_panel(bind!(s.color)).with_opacity()),
        empty_state(icons::INBOX, "No messages")
            .message("Messages you receive will appear here.")
            .action(button("Write one"))
            .height(260.0),
    ))
    .gap(16.0);
    row((left, fields, small, wheels, far)).gap(24.0).items(Align::Start).padding(24.0).background(k.background, 0.0)
}

#[test]
fn looks() {
    for dark in [false, true] {
        let mut h = Harness::with_size(Everything::default(), 1440.0, 860.0, gallery).scale(2.0);
        if dark {
            h = h.dark();
        }
        h.run(1.0);
        h.screenshot(if dark { "gallery-dark" } else { "gallery-light" });
    }
}

/// A lively backdrop for glass.
struct Backdrop;
impl_view!(Backdrop);
impl<S: 'static> Widget<S> for Backdrop {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let k = cx.theme().colors.clone();
        let r = cx.bounds();
        cx.scene.mesh_gradient(r, 0.0, &[k.pink, k.orange, k.blue, k.purple, k.teal], 3.0);
        for i in 0..30 {
            cx.scene.line(pt(i as f32 * 50.0, 0.0), pt(i as f32 * 50.0 - 200.0, r.h), 6.0, Color::white(0.35));
        }
    }
}

#[test]
fn looks_open() {
    for dark in [false, true] {
        for plain in [false, true] {
            for (name, label) in [("date", "Date"), ("time", "Time"), ("color", "Colour")] {
                let view = move |s: &Everything, _: &ViewCx| {
                    let fields = row((
                        date_picker(bind!(s.date)).label("Date").today(day(2026, 3, 12)),
                        time_picker(bind!(s.time)).label("Time"),
                        color_well(bind!(s.color)).label("Colour").with_opacity(),
                        wheel_picker(["Tiny", "Small", "Medium", "Large", "Huge", "Enormous"], bind!(s.size))
                            .label("Size"),
                    ))
                    .items(Align::Start)
                    .padding(30.0)
                    .position_in(Align::Start, Align::Start);
                    layers(((!plain).then_some(Backdrop), fields))
                };
                let mut h = Harness::with_size(Everything::default(), 620.0, 480.0, view).scale(2.0);
                if dark {
                    h = h.dark();
                }
                let r = h.get(label).rect;
                h.click(pt(r.right() - 12.0, r.center().y));
                h.key(NamedKey::ArrowLeft);
                h.run(0.5);
                h.move_to(pt(200.0, 260.0));
                h.settle();
                h.screenshot(&format!(
                    "open-{name}-{}-{}",
                    if plain { "plain" } else { "glass" },
                    if dark { "dark" } else { "light" }
                ));
            }
        }
    }
}

#[test]
fn looks_charts() {
    for dark in [false, true] {
        let view = |_: &(), _: &ViewCx| {
            let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
            let v = [3.0, 7.0, 4.5, 9.0, 6.0, 0.0, 2.0];
            grid_columns(
                3,
                16.0,
                (
                    card(bar_chart(days.into_iter().zip(v)).label("Bars")),
                    card(
                        line_chart(days.into_iter().zip(v.map(|v| v * 130.0)))
                            .label("Line")
                            .format(|v| format!("${v:.0}")),
                    ),
                    card(bar_chart(days.into_iter().zip([3.0, -2.0, 4.0, -1.0, f32::NAN, 1.0, 2.0])).label("Negative")),
                    card(
                        line_chart(
                            (0..3000).map(|i| {
                                (format!("t{i}"), (i as f32 * 0.01).sin() * 40.0 + (i as f32 * 0.7).sin() * 9.0)
                            }),
                        )
                        .label("Many"),
                    ),
                    card(bar_chart(Vec::<(String, f32)>::new()).label("Empty")),
                    card(line_chart([("only", 4.0)])),
                    row((
                        text("Visitors"),
                        sparkline([1.0, 3.0, 2.0, 5.0, 4.0, 7.0]),
                        sparkline([2.0, 2.0]),
                        sparkline([]),
                    )),
                ),
            )
            .padding(24.0)
        };
        let mut h = Harness::with_size((), 960.0, 520.0, view).scale(2.0);
        if dark {
            h = h.dark();
        }
        h.move_to(h.get(if dark { "Bars" } else { "Line" }).rect.center());
        h.settle();
        h.screenshot(if dark { "charts-dark" } else { "charts-light" });
    }
}

#[test]
fn looks_states() {
    for dark in [false, true] {
        let view = |s: &Everything, _: &ViewCx| {
            let sizes = [ControlSize::Small, ControlSize::Regular, ControlSize::Large, ControlSize::ExtraLarge];
            let line = |size, off: bool| {
                row((
                    date_picker(bind!(s.date)).label("Date"),
                    time_picker(bind!(s.time)),
                    color_well(bind!(s.color)),
                    chip("Chip").selected(bind!(s.on)),
                    chip("Gone").on_remove("Remove", |_, _| {}),
                    badge(8),
                    progress_ring(0.6),
                    spinner(),
                    progress_bar(0.5).label("Bar").show_percent().width(120.0),
                    label(icons::STAR, "Label"),
                ))
                .control_size(size)
                .disabled(off)
            };
            let lines = column(
                sizes.map(|z| line(z, false)).into_iter().chain([line(ControlSize::Regular, true)]).collect::<Vec<_>>(),
            );
            let cal = |label: &str| card(calendar(bind!(s.date)).today(day(2026, 3, 12))).access_label(label);
            column((
                lines,
                row((cal("a"), cal("b"), card(color_panel(bind!(s.color)).with_opacity()))).items(Align::Start),
            ))
            .gap(20.0)
            .padding(24.0)
        };
        let s = Everything { color: Color::rgba(0.9, 0.3, 0.5, 0.45), ..Everything::default() };
        let mut h = Harness::with_size(s, 1080.0, 780.0, view).scale(2.0);
        if dark {
            h = h.dark();
        }
        h.settings(Settings { reduce_motion: true, ..Settings::default() });
        h.click_label("March 2026");
        if dark {
            h.click_label("2026");
        }
        for _ in 0..if dark { 1 } else { 27 } {
            h.key(NamedKey::Tab);
        }
        h.run(1.0);
        h.screenshot(if dark { "states-dark" } else { "states-light" });
    }
}

#[allow(dead_code)]
mod planner;

fn planner_app(w: f32, h: f32) -> Harness<planner::Planner> {
    Harness::with_size(planner::Planner::new(day(2026, 3, 12)), w, h, planner::view)
}

#[test]
fn looks_planner() {
    for dark in [false, true] {
        let mut h = planner_app(1040.0, 760.0).scale(2.0);
        if dark {
            h = h.dark();
        }
        h.settle();
        h.screenshot(if dark { "planner-dark" } else { "planner-light" });
    }
}

use accesskit::{Action, ActionData, Role};

/// One component with a value of its own.
fn one<T: 'static>(value: T, view: impl Fn(&T, &ViewCx) -> El<T> + 'static) -> Harness<T> {
    Harness::with_size(value, 500.0, 480.0, view)
}
/// A binding to the whole state.
fn own<T: Copy>(v: &T) -> Binding<T, T> {
    Binding::new(*v, |s: &mut T, v, _| *s = v)
}
fn say(v: &str) -> Option<ActionData> {
    Some(ActionData::Value(v.into()))
}
const SHIFT: Modifiers = Modifiers { shift: true, ctrl: false, alt: false, meta: false };

// ---- calendar ----------------------------------------------------------------

fn month(d: Date) -> Harness<Date> {
    one(d, |d, _| calendar(own(d)).today(day(2026, 3, 12)).el())
}

#[test]
fn calendar_picks_days_and_turns_pages() {
    let mut h = month(day(2026, 3, 18));
    assert!(h.exists("March 2026"));
    h.click_label("Tuesday, March 24, 2026");
    assert_eq!(h.state, day(2026, 3, 24));
    h.click_label("Next");
    assert!(h.exists("April 2026"));
    assert_eq!(h.state, day(2026, 3, 24), "looking around changes nothing");
    // A day of the next month on this page goes there.
    let (a, b) = (h.get("Thursday, April 30, 2026").rect, h.get("Wednesday, April 29, 2026").rect);
    h.click(a.center() + (a.center() - b.center()) * 2.0);
    assert_eq!(h.state, day(2026, 5, 2));
    assert!(h.exists("May 2026"));
    // Quick clicks run together instead of being lost.
    let p = h.get("Previous").rect.center();
    for _ in 0..5 {
        h.move_to(p);
        h.press();
        h.release();
        h.run(0.03);
    }
    h.settle();
    assert!(h.exists("December 2025"));
}

#[test]
fn calendar_keyboard_reaches_every_day() {
    let mut h = month(day(2024, 1, 31));
    h.click_label("Wednesday, January 31, 2024");
    for (k, mods, expected) in [
        (NamedKey::ArrowRight, Modifiers::default(), day(2024, 2, 1)),
        (NamedKey::ArrowUp, Modifiers::default(), day(2024, 1, 25)),
        (NamedKey::End, Modifiers::default(), day(2024, 1, 27)),
        (NamedKey::Home, Modifiers::default(), day(2024, 1, 21)),
        (NamedKey::ArrowDown, Modifiers::default(), day(2024, 1, 28)),
        (NamedKey::ArrowLeft, Modifiers::default(), day(2024, 1, 27)),
        (NamedKey::PageDown, Modifiers::default(), day(2024, 2, 27)),
        (NamedKey::PageUp, SHIFT, day(2023, 2, 27)),
    ] {
        h.key_with(k, mods);
        h.key(NamedKey::Enter);
        assert_eq!(h.state, expected, "{k:?}");
    }
}

#[test]
fn calendar_zooms_out_to_years() {
    let mut h = month(day(2026, 3, 18));
    h.click_label("March 2026");
    h.click_label("2026");
    assert!(h.exists("2016 – 2027"));
    h.click_label("2019");
    h.click_label("November 2019");
    assert!(h.exists("November 2019"));
    assert_eq!(h.state, day(2026, 3, 18));
    h.click_label("Monday, November 4, 2019");
    assert_eq!(h.state, day(2019, 11, 4));
}

#[test]
fn calendar_respects_limits() {
    let mut h = one(day(2026, 3, 18), |d, _| {
        calendar(own(d)).min(day(2026, 3, 10)).max(day(2026, 3, 20)).allow(|d| d.weekday() != Weekday::Thursday).el()
    });
    for label in ["Monday, March 9, 2026", "Saturday, March 21, 2026", "Thursday, March 12, 2026"] {
        h.click_label(label);
        assert!(h.get(label).node.is_disabled());
        assert_eq!(h.state, day(2026, 3, 18));
    }
    assert!(h.get("Next").node.is_disabled());
    h.click_label("Tuesday, March 10, 2026");
    h.key(NamedKey::PageUp);
    h.key(NamedKey::Enter);
    assert_eq!(h.state, day(2026, 3, 10));
    // Limits the wrong way round leave nothing to pick, but do no harm.
    let mut h = one(day(2026, 3, 18), |d, _| calendar(*d).min(day(2027, 1, 1)).max(day(2025, 1, 1)).el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::PageDown);
    h.key(NamedKey::Enter);
    assert_eq!(h.state, day(2026, 3, 18));
}

#[test]
fn calendar_selects_ranges_in_any_direction() {
    let r = |a, b| DateRange::new(day(2026, 3, a), day(2026, 3, b));
    let view = |r: &DateRange, _: &ViewCx| calendar(own(r)).el();
    let mut h = one(r(3, 5), view);
    h.click_label("Friday, March 20, 2026");
    assert_eq!(h.state, r(20, 20));
    h.click_label("Tuesday, March 10, 2026");
    assert_eq!(h.state, r(10, 20));
    assert_eq!(h.state.days(), 11);
    // Dragging picks both ends at once.
    let (a, b) = (h.get("Monday, March 2, 2026").rect.center(), h.get("Wednesday, March 11, 2026").rect.center());
    h.drag(a, b);
    assert_eq!(h.state, r(2, 11));
    // The end can be on another page.
    h.click_label("Tuesday, March 31, 2026");
    h.click_label("Next");
    h.click_label("Thursday, April 16, 2026");
    assert_eq!(h.state, DateRange::new(day(2026, 3, 31), day(2026, 4, 16)));
}

#[test]
fn calendar_shows_optional_dates_and_the_ends_of_time() {
    let mut h = one(None, |d: &Option<Date>, _| calendar(own(d)).today(day(2026, 3, 12)).el());
    h.click_label("Friday, March 13, 2026");
    assert_eq!(h.state, Some(day(2026, 3, 13)));
    for (end, key) in [(Date::MIN, NamedKey::PageUp), (Date::MAX, NamedKey::PageDown)] {
        let mut h = month(end);
        h.key(NamedKey::Tab);
        for _ in 0..4 {
            h.key(NamedKey::Tab);
            h.key(key);
        }
        h.settle();
        h.key_with(key, SHIFT);
        assert_eq!(h.state, end);
    }
}

// ---- fields ------------------------------------------------------------------

fn date_field(d: Date) -> Harness<Date> {
    one(d, |d, _| date_picker(own(d)).label("Day").today(day(2026, 3, 12)).el().padding(20.0))
}
fn time_field(t: Time, f: impl Fn(TimePicker<Time>) -> TimePicker<Time> + 'static) -> Harness<Time> {
    one(t, move |t, _| f(time_picker(own(t)).label("Time")).el().padding(20.0))
}

#[test]
fn dates_can_be_typed() {
    let mut h = date_field(day(2026, 3, 18));
    h.key(NamedKey::Tab);
    h.type_text("jul");
    assert_eq!(h.state, day(2026, 7, 18));
    h.key(NamedKey::ArrowRight);
    h.type_text("312024");
    assert_eq!(h.state, day(2024, 7, 31), "every part moves on when it is complete");
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::ArrowLeft);
    h.type_text("2");
    h.settle();
    assert_eq!(h.state, day(2024, 2, 29), "a shorter month keeps the day possible");
    // Two digits are a year of this century, once the field is left.
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowRight);
    h.type_text("27");
    h.key(NamedKey::Tab);
    assert_eq!(h.state, day(2027, 2, 28));
}

#[test]
fn dates_step_paste_and_open() {
    let mut h = date_field(day(2026, 12, 31));
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowUp);
    assert_eq!(h.state, day(2026, 1, 31), "a part wraps around by itself");
    h.set_clipboard("2025-05-06");
    h.shortcut("cmd+v");
    assert_eq!(h.state, day(2025, 5, 6));
    h.set_clipboard("not a date");
    h.shortcut("cmd+v");
    assert_eq!(h.state, day(2025, 5, 6));
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some("2025-05-06"));
    h.key(NamedKey::Enter);
    h.settle();
    assert!(h.exists("May 2025"));
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::Enter);
    h.settle();
    assert_eq!(h.state, day(2025, 5, 7));
    assert!(!h.exists("May 2025"), "picking a day closes the calendar");
    assert_eq!(h.focused().map(|f| f.label), Some("Day".into()));
    h.access("Day", Action::SetValue, say("2020-02-29"));
    assert_eq!(h.state, day(2020, 2, 29));
}

#[test]
fn a_calendar_popover_closes_without_choosing() {
    let mut h = date_field(day(2026, 3, 18));
    let r = h.get("Day").rect;
    h.click(pt(r.right() - 12.0, r.center().y));
    h.settle();
    assert!(h.exists("March 2026"));
    h.key(NamedKey::Escape);
    h.settle();
    assert!(!h.exists("March 2026"));
    assert_eq!(h.state, day(2026, 3, 18));
}

#[test]
fn times_can_be_typed_and_stepped() {
    let mut h = time_field(Time::hm(17, 7), |t| t.minute_step(5));
    h.key(NamedKey::Tab);
    h.type_text("9");
    assert_eq!(h.state, Time::hm(21, 7), "9 cannot get longer, and it stays in the afternoon");
    h.key(NamedKey::ArrowUp);
    assert_eq!(h.state, Time::hm(21, 10), "steps go to round minutes");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state, Time::hm(21, 0));
    h.key(NamedKey::ArrowDown);
    assert_eq!(h.state, Time::hm(21, 55));
    h.key(NamedKey::ArrowRight);
    h.type_text("a");
    assert_eq!(h.state, Time::hm(9, 55));

    let mut h = time_field(Time::hm(8, 0), |t| t.hour12(false).seconds());
    h.key(NamedKey::Tab);
    h.type_text("235958");
    assert_eq!(h.state, Time::new(23, 59, 58).unwrap());
    let mut h = time_field(Time::hm(12, 0), |t| t.min(Time::hm(9, 0)).max(Time::hm(18, 0)).hour12(false));
    h.key(NamedKey::Tab);
    h.type_text("22");
    assert_eq!(h.state, Time::hm(18, 0));
}

#[test]
fn midnight_and_noon_on_a_twelve_hour_clock() {
    let mut h = time_field(Time::hm(0, 30), |t| t);
    assert_eq!(h.get("Time").value.as_deref(), Some("12:30 AM"));
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowRight);
    h.type_text("p");
    assert_eq!(h.state, Time::hm(12, 30));
}

#[test]
fn a_date_can_be_missing() {
    let view = |d: &Option<Date>, _: &ViewCx| {
        column([date_picker(own(d)).label("Day").placeholder("Never").today(day(2026, 3, 12))]).el()
    };
    let mut h = one(None, view);
    let value = |h: &Harness<Option<Date>>| h.get("Day").value.unwrap();
    assert_eq!(value(&h), "Never");
    assert!(!h.exists("Clear"), "nothing to clear yet");
    let width = h.get("Day").rect.w;
    h.click_label("Day");
    h.settle();
    assert_eq!(h.state, None, "a click does not choose");
    // Typing fills in the rest from today.
    h.type_text("jul");
    h.key(NamedKey::ArrowRight);
    h.type_text("42027");
    assert_eq!(h.state, Some(day(2027, 7, 4)));
    assert_eq!(h.get("Day").rect.w, width, "nothing moves");
    h.click_label("Clear");
    h.settle();
    assert_eq!((h.state, value(&h).as_str()), (None, "Never"));
    assert_eq!(h.focused().map(|f| f.label), Some("Day".into()));
    h.key(NamedKey::ArrowUp);
    assert_eq!(h.state, Some(day(2026, 3, 12)), "stepping begins with today");
    h.key(NamedKey::Delete);
    assert_eq!(h.state, None);
    // The calendar shows today, with nothing selected.
    h.key(NamedKey::Enter);
    h.settle();
    assert!(h.exists("March 2026"));
    assert_eq!(h.state, None);
    h.click_label("Friday, March 20, 2026");
    h.settle();
    assert_eq!(h.state, Some(day(2026, 3, 20)));
    h.access("Day", Action::SetValue, say("2026-05-06"));
    assert_eq!(h.state, Some(day(2026, 5, 6)));
    h.access("Day", Action::SetValue, say(""));
    assert_eq!(h.state, None);
    h.set_clipboard("2025-05-06");
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some("2025-05-06"), "nothing to copy");
    h.shortcut("cmd+v");
    assert_eq!(h.state, Some(day(2025, 5, 6)));

    // Fields that need a date have no such button, and keep what they have.
    let mut h = date_field(day(2026, 3, 18));
    h.key(NamedKey::Tab);
    h.key(NamedKey::Delete);
    h.access("Day", Action::SetValue, say(""));
    assert!(!h.exists("Clear"));
    assert_eq!(h.state, day(2026, 3, 18));
}

#[test]
fn a_time_can_be_missing() {
    let view = |t: &Option<Time>, _: &ViewCx| time_picker(own(t)).label("Time").hour12(false).el().padding(20.0);
    let mut h = one(None, view);
    assert_eq!(h.get("Time").value.as_deref(), Some("No time"));
    h.key(NamedKey::Tab);
    h.type_text("0930");
    assert_eq!(h.state, Some(Time::hm(9, 30)));
    h.click_label("Clear");
    assert_eq!(h.state, None);
    h.key(NamedKey::Enter);
    h.settle();
    assert!(h.state.is_some(), "the drums show a time, so that is chosen");
    // An empty field lets Tab pass.
    let mut h =
        one(None, |t: &Option<Time>, _: &ViewCx| column((time_picker(own(t)).label("Time"), button("next"))).el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().map(|f| f.label), Some("next".into()));
    assert_eq!(h.state, None);
}

/// With and without a value, at every size, for looking at.
#[test]
fn looks_optional() {
    for dark in [false, true] {
        let mut h = Harness::with_size((), 900.0, 260.0, |_, _| {
            let sizes = [ControlSize::Small, ControlSize::Regular, ControlSize::Large, ControlSize::ExtraLarge];
            let line = |s| {
                row((
                    date_picker(None::<Date>).label("a"),
                    date_picker(Binding::<(), _>::new(Some(day(2026, 9, 18)), |_, _, _| {})),
                    time_picker(None::<Time>),
                    time_picker(Binding::<(), _>::new(Some(Time::hm(17, 30)), |_, _, _| {})),
                ))
                .control_size(s)
            };
            column(sizes.map(line)).gap(12.0).items(Align::Start).padding(20.0)
        })
        .scale(2.0);
        if dark {
            h = h.dark();
        }
        h.key(NamedKey::Tab);
        h.settle();
        h.screenshot(if dark { "optional-dark" } else { "optional-light" });
    }
}

#[test]
fn names_can_be_translated() {
    let mut l = DateLocale::international();
    l.months[2] = "März".into();
    l.short_months[2] = "Mär".into();
    l.weekdays[2] = "Mittwoch".into();
    let l = std::rc::Rc::new(l);
    let mut h =
        one(day(2026, 3, 18), move |d, _| date_picker(own(d)).label("Tag").locale(l.clone()).el().padding(20.0));
    assert_eq!(h.get("Tag").value.as_deref(), Some("Mittwoch, 18 März 2026"));
    h.key(NamedKey::Tab);
    h.type_text("4");
    h.type_text("m\u{e4}");
    assert_eq!(h.state, day(2026, 3, 4));
    h.key(NamedKey::Enter);
    h.settle();
    assert!(h.exists("März 2026"));
}

// ---- wheels ------------------------------------------------------------------

fn wheel(at: usize) -> Harness<usize> {
    one(at, |s, _| {
        let names = (0..40).map(|i| format!("Row {i}"));
        wheel_picker(names, own(s)).label("Rows").el().padding(40.0)
    })
}

#[test]
fn wheels_snap_after_keys_clicks_and_flicks() {
    let mut h = wheel(5);
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowDown);
    h.settle();
    assert_eq!(h.state, 6);
    h.key(NamedKey::End);
    h.settle();
    assert_eq!(h.state, 39);
    h.key(NamedKey::ArrowDown);
    h.settle();
    assert_eq!(h.state, 39);
    h.key(NamedKey::Home);
    h.settle();
    assert_eq!(h.state, 0);
    // The row below the lens comes into it when clicked.
    let c = h.get("Rows").rect.center();
    h.click(pt(c.x, c.y + 32.0));
    h.settle();
    assert_eq!(h.state, 1);
    h.swipe(pt(c.x, c.y + 60.0), pt(c.x, c.y - 60.0), 0.08);
    h.settle();
    assert!(h.state > 5, "a flick goes further than the finger: {}", h.state);
    let before = h.state;
    h.wheel(c, 32.0 * 3.0);
    h.settle();
    assert_ne!(h.state, before);
    assert!(!h.is_animating());
    h.type_text("Row 22");
    h.settle();
    assert_eq!(h.state, 22, "typing searches");
}

#[test]
fn wheels_follow_the_app_and_screen_readers() {
    let mut h = wheel(3);
    assert_eq!(h.get("Rows").value.as_deref(), Some("Row 3"));
    assert_eq!(h.get("Rows").role, Role::SpinButton);
    h.state = 30;
    h.resize(500.0, 400.0);
    h.settle();
    assert_eq!(h.get("Rows").value.as_deref(), Some("Row 30"));
    h.access("Rows", Action::Increment, None);
    assert_eq!(h.state, 31);
    h.access("Rows", Action::SetValue, say("Row 7"));
    assert_eq!(h.state, 7);
    // Nothing to choose from, or a selection that does not exist.
    for (n, at) in [(0, 0), (0, 9), (2, 99)] {
        let mut h = one(at, move |s, _| wheel_picker_with(n, |i| i.to_string(), own(s)).label("w").looping().el());
        h.key(NamedKey::Tab);
        h.key(NamedKey::ArrowUp);
        h.settle();
        assert!(n == 0 || h.state < n);
    }
}

#[test]
fn time_and_duration_wheels() {
    let mut h = one(Time::hm(23, 45), |t, _| time_wheel(own(t)).hour12(false).minute_step(15).el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowDown);
    h.settle();
    assert_eq!(h.state, Time::hm(0, 45), "hours go round");
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowUp);
    h.settle();
    assert_eq!(h.state, Time::hm(0, 30));

    let mut h = one(Duration::from_secs(5400), |d, _| duration_wheel(own(d)).max_hours(5).el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::End);
    h.settle();
    assert_eq!(h.state, Duration::from_secs(5 * 3600 + 1800));
}

// ---- colours -----------------------------------------------------------------

fn panel(c: Color) -> Harness<Color> {
    one(c, |c, _| color_panel(own(c)).with_opacity().el().padding(20.0))
}
fn code(c: Color) -> String {
    c.to_hex()
}

#[test]
fn colours_follow_the_pointer() {
    let mut h = panel(Color::hex(0xFF0000));
    let r = h.get("Saturation and brightness").rect;
    h.drag(r.center(), pt(r.x - 40.0, r.y - 40.0));
    assert_eq!(code(h.state), "#FFFFFF", "beyond the corner is the corner");
    // White has no hue, but the slider has not moved.
    let hue = h.get("Hue").rect;
    h.click(hue.center());
    assert_eq!(code(h.state), "#FFFFFF");
    h.drag(r.center(), pt(r.right() + 9.0, r.y - 9.0));
    assert_eq!(code(h.state), "#00FFFF", "the hue chosen while white is used");
    h.drag(r.center(), pt(r.right() + 9.0, r.bottom() + 9.0));
    assert_eq!(code(h.state), "#000000");
    h.drag(r.center(), pt(r.right() + 9.0, r.y - 9.0));
    assert_eq!(code(h.state), "#00FFFF", "black keeps the hue as well");
    let a = h.get("Opacity").rect;
    h.click(a.center());
    assert!((h.state.a - 0.5).abs() < 0.02);
}

#[test]
fn colours_can_be_typed_and_pasted() {
    let mut h = panel(Color::hex(0x3E9BFF));
    assert_eq!(h.get("Hex code").value.as_deref(), Some("#3E9BFF"));
    h.click_label("Hex code");
    h.type_text("34c7");
    assert_eq!(code(h.state), "#3E9BFF", "not a colour yet");
    h.type_text("59");
    assert_eq!(code(h.state), "#34C759");
    h.set_clipboard("#ff8000");
    h.shortcut("cmd+v");
    assert_eq!(code(h.state), "#FF8000");
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().as_deref(), Some("#FF8000"));
    h.type_text("zz");
    h.key(NamedKey::Enter);
    assert_eq!(code(h.state), "#FF8000");
}

#[test]
fn colours_with_keys_and_screen_readers() {
    let mut h = panel(Color::hex(0xFF0000));
    h.access("Hue", Action::SetValue, say("120"));
    assert_eq!(code(h.state), "#00FF00");
    h.access("Opacity", Action::SetValue, Some(ActionData::NumericValue(25.0)));
    assert!((h.state.a - 0.25).abs() < 0.01);
    h.access("Opacity", Action::SetValue, say("NaN"));
    h.access("Opacity", Action::Increment, None);
    assert!((h.state.a - 0.30).abs() < 0.01);
    h.click_label("Saturation and brightness");
    h.key(NamedKey::ArrowLeft);
    h.key_with(NamedKey::ArrowDown, SHIFT);
    let (_, s, v) = h.state.to_hsv();
    assert!((s - 0.49).abs() < 0.02 && (v - 0.40).abs() < 0.02, "{s} {v}");
    // Swatches are one Tab stop with arrow keys inside.
    h.click_label("Hex code");
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().map(|f| f.label), Some("Swatches".into()));
    for k in [NamedKey::ArrowDown, NamedKey::End, NamedKey::Space] {
        h.key(k);
    }
    assert_eq!(code(h.state), "#FFFFFF");
}

#[test]
fn a_colour_well_opens_its_panel() {
    let mut h = one(Color::rgba(f32::NAN, 7.0, -1.0, 1.0), |c, _| {
        color_well(own(c)).label("Paint").swatches([Color::hex(0x123456)]).el()
    });
    h.click_label("Paint");
    h.settle();
    assert!(!h.exists("Opacity"), "only if asked for");
    h.click_label("#123456");
    assert_eq!(code(h.state), "#123456");
    h.key(NamedKey::Escape);
    h.settle();
    assert_eq!(h.get("Paint").value.as_deref(), Some("#123456"));
    assert!(!h.exists("Hue"));
}

// ---- progress ----------------------------------------------------------------

#[test]
fn progress_survives_strange_numbers() {
    for f in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -3.0, 0.0, 0.5, 1e20] {
        let mut h = one(f, |f, _| {
            column((
                progress_bar(*f).label("bar").show_percent(),
                progress_ring(*f).show_percent().colors([Color::BLACK, Color::WHITE]),
                goal_rings([goal("a", *f, Color::BLACK), goal("b", *f, Color::WHITE)]),
                gauge(*f, 5.0..=-5.0).label("gauge").colors(vec![]),
                gauge(*f, f32::NAN..=*f).linear().show_limits(),
                sparkline([*f, 1.0, *f]),
                bar_chart([("a", *f), ("b", 1.0)]),
                line_chart([("a", *f), ("b", 1.0), ("c", *f)]),
            ))
            .el()
        });
        h.settle();
        h.render();
        let v = h.get("bar").value.unwrap();
        assert!(matches!(v.as_str(), "0%" | "50%" | "100%"), "{f}: {v}");
    }
}

#[test]
fn activity_moves_only_while_visible() {
    let view = |show: &bool, _: &ViewCx| {
        let busy = column((spinner(), indeterminate_bar(), skeleton()));
        scroll(column((gap(if *show { 10.0 } else { 2000.0 }), busy.height(100.0)))).el()
    };
    let mut h = one(true, view);
    h.run(1.0);
    assert!(h.is_animating());
    let mut h = one(false, view);
    h.settle();
    assert!(!h.is_animating(), "nothing moves out of sight");
    // With reduced motion the same indicators leave the interface idle between beats.
    let mut h = one(true, view);
    h.settings(Settings { reduce_motion: true, ..Settings::default() });
    h.settle();
    assert!(!h.is_animating());
    assert!(h.get("Loading").node.is_busy());
}

#[test]
fn charts_are_read_with_pointer_and_keys() {
    let mut h = one((), |_, _| {
        bar_chart([("Mon", 3.0), ("Tue", 5.5), ("Wed", f32::NAN)]).label("Work").format(|v| format!("{v} h")).el()
    });
    assert!(h.get("Work").value.unwrap().starts_with("Mon 3 h, Tue 5.5 h"));
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.get("Work").value.as_deref(), Some("Tue 5.5 h"));
    h.access("Work", Action::Decrement, None);
    assert_eq!(h.get("Work").value.as_deref(), Some("Mon 3 h"));
}

type Rows = Vec<(&'static str, [f32; 2])>;
const BLUE: Color = Color::rgb(0.1, 0.2, 0.9);
const RED: Color = Color::rgb(0.9, 0.2, 0.1);
/// Everything filled in one colour, from left to right.
fn filled<T: 'static>(h: &Harness<T>, c: Color) -> Vec<Rect> {
    // The first eight pixels are the spot in the legend.
    let mine = |d: &Drawn| d.kind == "fill" && d.color == c && d.rect.size() != Size::square(8.0);
    let mut all: Vec<_> = h.drawn().into_iter().filter(mine).map(|d| d.rect).collect();
    all.sort_by(|a, b| a.x.total_cmp(&b.x));
    all
}
fn two(rows: Rows, f: impl Fn(Chart) -> Chart + 'static) -> Harness<Rows> {
    let mut h = Harness::with_size(rows, 400.0, 240.0, move |rows: &Rows, _| {
        f(bar_chart(rows.clone()).series(["In", "Out"]).colors([BLUE, RED]).label("Flow")).height(200.0)
    });
    h.settle();
    h
}

#[test]
fn bars_of_several_series_are_grouped_or_stacked() {
    let rows = vec![("a", [40.0, 20.0]), ("b", [10.0, -20.0])];
    let h = two(rows.clone(), |c| c);
    let (blue, red) = (filled(&h, BLUE), filled(&h, RED));
    assert_eq!((blue.len(), red.len()), (2, 2));
    assert!(red[0].x - blue[0].right() > 1.0 && red[0].x - blue[0].right() < 3.0, "next to each other with a gap");
    assert_eq!(blue[0].bottom(), red[0].bottom(), "on the same line");
    assert!((blue[0].h / red[0].h - 2.0).abs() < 0.01);
    assert!((red[1].y - blue[1].bottom()).abs() < 0.01, "negative values go down from zero");

    let h = two(rows, Chart::stacked);
    let (blue, red) = (filled(&h, BLUE), filled(&h, RED));
    assert_eq!(blue[0].x, red[0].x);
    assert!(red[0].bottom() < blue[0].y + 2.0 && red[0].bottom() >= blue[0].y - 2.0, "on top of each other");
    assert!((1.0..2.5).contains(&(red[1].y - blue[1].bottom())), "above and below zero");
}

#[test]
fn charts_move_from_old_values_to_new_ones() {
    let mut h = two(vec![("a", [40.0, 20.0]), ("b", [40.0, 40.0])], |c| c);
    let height = |h: &Harness<Rows>| filled(h, BLUE)[0].h;
    let before = height(&h);
    h.update(|rows| rows[0].1[0] = 10.0);
    assert!((height(&h) - before).abs() < 0.5, "{} {before}", height(&h));
    h.run(0.1);
    let between = height(&h);
    assert!(between < before - 2.0 && between > before / 4.0 + 2.0, "{between} of {before}");
    h.settle();
    assert!((height(&h) - before / 4.0).abs() < 0.01);
    // Another row makes room for itself and grows.
    h.update(|rows| rows.push(("c", [40.0, 40.0])));
    assert!(filled(&h, BLUE).get(2).is_none_or(|r| r.h < 1.0));
    h.settle();
    assert!((filled(&h, BLUE)[2].h - before).abs() < 0.01);
    h.settings(Settings { reduce_motion: true, ..Settings::default() });
    h.update(|rows| rows[0].1[0] = 40.0);
    assert!((height(&h) - before).abs() < 0.01, "at once with reduced motion");
    assert!(!h.is_animating());
    h.update(Vec::clear);
    h.settle();
    assert!(filled(&h, BLUE).is_empty());
}

#[test]
fn every_value_of_a_chart_can_be_read() {
    let rows = vec![("Mon", [3.0, 1.5]), ("Tue", [f32::NAN, 2.0]), ("Wed", [4.0, 0.0])];
    let mut h = two(rows, |c| c.stacked().format(|v| format!("{v} km")));
    assert_eq!(h.get("Flow").value.unwrap(), "Mon: In 3 km, Out 1.5 km; Tue: In –, Out 2 km; Wed: In 4 km, Out 0 km");
    // Each group is an element of its own, at its place.
    let (mon, wed) = (h.get("Mon"), h.get("Wed"));
    assert_eq!(mon.value.as_deref(), Some("In 3 km, Out 1.5 km"));
    assert!(mon.rect.right() < wed.rect.x && h.get("Flow").rect.contains_rect(&wed.rect));
    h.key(NamedKey::Tab);
    h.key(NamedKey::End);
    assert_eq!(h.get("Flow").value.as_deref(), Some("Wed: In 4 km, Out 0 km"));
    h.key(NamedKey::ArrowLeft);
    assert_eq!(h.get("Flow").value.as_deref(), Some("Tue: In –, Out 2 km"));
    h.key(NamedKey::Escape);
    assert!(h.get("Flow").value.unwrap().starts_with("Mon"), "back to the whole");

    // Long ones are read with the keys.
    let mut h = one((), |_, _| line_chart((0..5000).map(|i| (i.to_string(), i as f32))).label("Long").el());
    h.key(NamedKey::Tab);
    h.key(NamedKey::Home);
    h.key(NamedKey::PageDown);
    assert_eq!(h.get("Long").value.as_deref(), Some("500 500"));
    h.key(NamedKey::End);
    assert_eq!(h.get("Long").value.as_deref(), Some("4999 4,999"));
}

#[test]
fn a_finger_reads_a_chart_or_scrolls_past_it() {
    let mut h = Harness::with_size((), 300.0, 300.0, |_, _| {
        let chart = line_chart([("a", 1.0), ("b", 2.0), ("c", 3.0)]).label("Line");
        scroll(column((chart, gap(800.0)))).el()
    });
    h.settle();
    // The panel with the value is the only thing with a shadow.
    let shown = |h: &Harness<()>| h.drawn().iter().find(|d| d.kind == "shadow").map(|d| d.rect.center().x);
    let y = |h: &Harness<()>| h.get("Line").rect.y;
    let (r, top) = (h.get("Line").rect, y(&h));
    let touch = |h: &mut Harness<()>, phase, x: f32, y: f32| {
        h.input(Input::Touch { id: 1, phase, pos: pt(x, y) });
        h.run(0.05);
    };
    touch(&mut h, TouchPhase::Down, r.x + 20.0, 80.0);
    let first = shown(&h).unwrap();
    touch(&mut h, TouchPhase::Move, r.x + 60.0, 82.0);
    touch(&mut h, TouchPhase::Move, r.x + 200.0, 140.0);
    assert!(shown(&h).unwrap() > first + 50.0);
    assert_eq!(y(&h), top, "it does not scroll");
    touch(&mut h, TouchPhase::Up, r.x + 200.0, 140.0);
    h.settle();
    assert_eq!(shown(&h), None);
    touch(&mut h, TouchPhase::Down, 150.0, 80.0);
    touch(&mut h, TouchPhase::Move, 152.0, 50.0);
    touch(&mut h, TouchPhase::Move, 152.0, 20.0);
    assert!(y(&h) < top, "up and down still scrolls");
    assert_eq!(shown(&h), None);
}

#[test]
fn a_legend_leaves_room_for_its_chart() {
    let mut h = Harness::with_size((), 300.0, 400.0, |_, _| {
        let many = || (0..90).map(|i| (format!("Part {i}"), 1.0 + i as f32));
        let series = (0..90).map(|i| format!("Series {i}"));
        let lines = line_chart([("Mon", [1.0; 90]), ("Tue", [2.0; 90])]).series(series);
        column((donut_chart(many()).height(130.0), lines.height(130.0), text("Below"))).gap(20.0).el()
    });
    h.settle();
    h.screenshot("legend-many");
    let texts = h.drawn().into_iter().filter(|d| d.kind == "text").map(|d| d.rect);
    let (donut, lines): (Vec<_>, Vec<_>) = texts.take_while(|r| r.y < 285.0).partition(|r| r.y < 140.0);
    assert!(donut.iter().all(|r| r.bottom() <= 131.0) && donut.len() > 4, "{donut:?}");
    assert!(lines.iter().all(|r| r.bottom() <= 281.0) && lines.len() > 4, "{lines:?}");
}

#[test]
fn a_donut_shows_shares() {
    let view = |v: &Vec<(&'static str, f32)>, _: &ViewCx| {
        donut_chart(v.clone()).label("Storage").format(|v| format!("{v} GB")).el()
    };
    let mut h = Harness::with_size(vec![("Photos", 75.0), ("Music", 25.0), ("Odd", f32::NAN)], 400.0, 200.0, view);
    h.settle();
    assert_eq!(h.get("Storage").value.unwrap(), "Photos 75 GB, 75%; Music 25 GB, 25%; Odd 0 GB, 0%");
    assert_eq!(h.get("Music").value.as_deref(), Some("25 GB, 25%"));
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.get("Storage").value.as_deref(), Some("Music 25 GB, 25%"));
    // Without space for values next to it, the parts are found in the ring itself.
    h.resize(200.0, 200.0);
    h.settle();
    h.key(NamedKey::Escape);
    let there = h.get("Music").rect;
    assert!(there.w < 30.0 && there.center().x < 100.0 && there.center().y < 100.0, "{there:?}");
    let texts = |h: &Harness<_>| h.drawn().iter().filter(|d| d.kind == "text").count();
    let before = texts(&h);
    h.move_to(there.center());
    h.settle();
    assert_eq!(texts(&h), before, "the part is in the middle instead of the sum");
    // Little space, nothing in it, and nothing at all.
    for (w, rows) in
        [(120.0, vec![("a", 1.0), ("b", 2.0)]), (300.0, vec![("a", 0.0)]), (300.0, vec![]), (0.0, vec![("a", 1.0)])]
    {
        h.resize(w, w);
        h.update(|v| *v = rows);
        h.settle();
        h.render();
    }
}

/// Several series in all their forms, for looking at.
#[test]
fn looks_series() {
    let quarters = ["Q1", "Q2", "Q3", "Q4"];
    let view = move |_: &(), _: &ViewCx| {
        let three = [[42.0, 30.0, 12.0], [55.0, 28.0, 18.0], [38.0, 41.0, 9.0], [61.0, 35.0, 24.0]];
        let mixed = [[12.0, -4.0, 5.0], [9.0, -7.5, 3.0], [-3.0, -2.0, 6.0], [14.0, -5.0, 2.0]];
        let names = ["Europe", "Asia", "Americas"];
        let hours = |k: f32| {
            (0..48).map(move |i| {
                (format!("{i}"), [0.0, 1.0, 2.0].map(|s| ((i as f32 + s * 9.0) * 0.16).sin() * k + 8.0 - s * 2.0))
            })
        };
        let money = |v: f32| format!("€{v:.0}");
        grid_columns(
            3,
            16.0,
            (
                card(bar_chart(quarters.into_iter().zip(three)).series(names).label("Grouped").format(money)),
                card(bar_chart(quarters.into_iter().zip(three)).series(names).stacked().label("Stacked").format(money)),
                card(bar_chart(quarters.into_iter().zip(mixed)).series(names).stacked().label("Above and below")),
                card(line_chart(hours(3.0)).series(names).label("Lines").format(|v| format!("{v:.1}°"))),
                card(line_chart(hours(6.0)).series(names).area().label("Areas")),
                card(line_chart(hours(1.5)).series(names).stacked().label("Stacked areas")),
                card(
                    donut_chart([("Photos", 48.0), ("Apps", 21.0), ("Music", 9.0), ("Mail", 4.5), ("Other", 1.0)])
                        .label("Donut")
                        .format(|v| format!("{v} GB")),
                ),
                card(donut_chart([("Rent", 900.0), ("Food", 410.0), ("Fun", 160.0)]).label("Narrow").width(170.0)),
                card(
                    line_chart((2015..2027).map(|y| (y.to_string(), 980.0 + ((y * 7) % 11) as f32 * 4.0)))
                        .label("Not from zero"),
                ),
            ),
        )
        .padding(24.0)
    };
    for (name, dark, direction, at) in [
        ("series-light", false, LayoutDirection::LeftToRight, Some("Grouped")),
        ("series-dark", true, LayoutDirection::LeftToRight, Some("Stacked")),
        ("series-lines", false, LayoutDirection::LeftToRight, Some("Lines")),
        ("series-narrow", false, LayoutDirection::RightToLeft, Some("Food")),
        ("series-donut", true, LayoutDirection::LeftToRight, Some("Apps")),
        ("series-rtl", false, LayoutDirection::RightToLeft, Some("Areas")),
    ] {
        let mut h = Harness::with_size((), 1080.0, 780.0, view).scale(2.0);
        if dark {
            h = h.dark();
        }
        let appearance = if dark { Some(Appearance::Dark) } else { None };
        h.settings(Settings { direction: Some(direction), appearance, ..Settings::default() });
        h.settle();
        if let Some(at) = at {
            h.move_to(h.get(at).rect.center() - pt(if ["Apps", "Food"].contains(&at) { 0.0 } else { 20.0 }, 0.0));
        }
        h.settle();
        h.screenshot(name);
    }
}

// ---- small components --------------------------------------------------------

#[test]
fn chips_select_and_remove() {
    #[derive(Default)]
    struct S {
        on: bool,
        tags: Vec<&'static str>,
    }
    let view = |s: &S, _: &ViewCx| {
        let tags = s.tags.iter().enumerate().map(|(i, t)| {
            let remove = move |s: &mut S, _: &mut Cx| {
                s.tags.remove(i);
            };
            chip(*t).on_remove(format!("Remove {t}"), remove)
        });
        let filter = std::iter::once(chip("Filter").selected(bind!(s.on)));
        wrap_row(8.0, filter.chain(tags).collect::<Vec<_>>())
    };
    let mut h = one(S { on: false, tags: vec!["red", "blue"] }, view);
    h.click_label("Filter");
    assert!(h.state.on);
    h.key(NamedKey::Tab);
    h.key(NamedKey::Space);
    assert!(!h.state.on);
    h.click_label("Remove red");
    assert_eq!(h.state.tags, ["blue"]);
    h.key(NamedKey::Tab);
    h.key(NamedKey::Delete);
    assert!(h.state.tags.is_empty(), "the Delete key removes the focused chip");
}

#[test]
fn page_dots_cards_and_badges() {
    #[derive(Default)]
    struct S {
        page: usize,
        opened: u32,
    }
    let mut h = one(S::default(), |s, _| {
        column((
            page_dots(5, bind!(s.page)).label("Page"),
            page_dots(0, 3),
            page_dots(3, 99),
            card(text("inside")).label("Venue").on_press(|s: &mut S, _| s.opened += 1),
            badge(1200).label("unread"),
            badge(0),
            avatar_stack(vec![]),
            avatar("  "),
            kbd("cmd+k"),
            skeleton_text(0),
        ))
        .el()
    });
    h.settings(Settings { reduce_motion: true, ..Settings::default() });
    h.access("Page", Action::Increment, None);
    assert_eq!(h.state.page, 1);
    h.key(NamedKey::Tab);
    h.key(NamedKey::End);
    assert_eq!(h.state.page, 4);
    let r = h.get("Page").rect;
    h.click(pt(r.x + 14.0, r.center().y));
    assert_eq!(h.state.page, 0);
    h.click_label("Venue");
    h.access("Venue", Action::Click, None);
    assert_eq!(h.state.opened, 2);
    h.render();
}

#[test]
fn everything_fits_into_nothing_and_can_be_disabled() {
    for (w, height) in [(0.0, 0.0), (1.0, 1.0), (30.0, 2000.0), (3000.0, 20.0)] {
        for size in [ControlSize::Small, ControlSize::ExtraLarge] {
            let mut h = Harness::with_size(Everything::default(), w, height, move |s, cx| {
                gallery(s, cx).control_size(size).disabled(true)
            });
            h.run(0.2);
            h.render();
            h.key(NamedKey::Tab);
            assert!(h.focused().is_none(), "nothing disabled takes the focus");
            for label in ["Date", "Time", "Colour", "Size"] {
                let p = h.get(label).rect.center();
                h.click(p);
                h.wheel(p, 40.0);
            }
            assert_eq!(h.state.size, 2);
        }
    }
}

// ---- together ----------------------------------------------------------------

#[test]
fn the_planner_works() {
    let mut h = planner_app(1040.0, 760.0);
    h.settle();
    h.click_label("Book club");
    assert_eq!((h.state.open, h.state.day), (1, day(2026, 3, 20)));
    h.click_label("Saturday, March 28, 2026");
    assert_eq!(h.state.open, 2, "days with a plan open it");
    h.click_label("Catering");
    assert!(h.state.plans[2].tasks[2].1);
    h.access("Day of the event", Action::SetValue, say("2026-04-02"));
    assert_eq!(h.state.plans[2].date, day(2026, 4, 2));
    assert!(h.exists("April 2026"), "the calendar follows");
    // At rest nothing is left to draw.
    h.settle();
    assert!(!h.is_animating());
}

#[test]
fn a_disabled_field_forgets_what_was_half_typed() {
    let mut h = one((Color::hex(0x3E9BFF), false), |s: &(Color, bool), _| {
        color_panel(bind!(s.0)).el().disabled(s.1).padding(20.0)
    });
    h.click_label("Hex code");
    h.type_text("34c7");
    assert_eq!(h.get("Hex code").value.as_deref(), Some("#34C7"), "read as it is typed");
    h.state.1 = true;
    h.input(Input::WindowActive(true));
    h.settle();
    assert_eq!(h.get("Hex code").value.as_deref(), Some("#3E9BFF"));
    h.state.1 = false;
    h.input(Input::WindowActive(true));
    h.click_label("Hex code");
    assert_eq!(h.get("Hex code").value.as_deref(), Some("#3E9BFF"));

    let mut h = one((day(2026, 3, 18), false), |s: &(Date, bool), _| {
        date_picker(bind!(s.0)).label("Due").el().disabled(s.1).padding(20.0)
    });
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowRight);
    h.type_text("19");
    h.state.1 = true;
    h.input(Input::WindowActive(true));
    h.settle();
    assert_eq!(h.state.0, day(2026, 3, 18));
}

#[test]
fn the_parts_of_a_date_are_read_one_by_one() {
    use accesskit_consumer::Tree;
    let heard = |h: &Harness<Date>| {
        let t = Tree::new(h.access_tree(), true);
        let f = t.state().focus().unwrap();
        (f.label().unwrap_or_default(), f.value().unwrap_or_default())
    };
    let is = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let mut h =
        one(day(2026, 3, 18), |d, _| date_picker(own(d)).label("Due").today(day(2026, 3, 12)).el().padding(20.0));
    h.key(NamedKey::Tab);
    assert_eq!(heard(&h), is("Month", "March"));
    h.key(NamedKey::ArrowUp);
    assert_eq!(heard(&h), is("Month", "April"));
    h.key(NamedKey::ArrowRight);
    assert_eq!(heard(&h), is("Day", "18"));
    h.access("Day", Action::Increment, None);
    assert_eq!((h.state, heard(&h)), (day(2026, 4, 19), is("Day", "19")));
    // Digits of any script, and dates as people write them.
    h.type_text("٢٧");
    assert_eq!(h.state, day(2026, 4, 27));
    h.set_clipboard("Saturday, February 7, 2026");
    h.shortcut("cmd+v");
    assert_eq!(h.state, day(2026, 2, 7));
}
