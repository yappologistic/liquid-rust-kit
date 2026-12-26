use std::time::Duration;

use liquid_rust::*;

use crate::{Gallery, card, cards, setting};

pub struct State {
    day: Date,
    reminder: Option<Date>,
    until: Option<Time>,
    trip: DateRange,
    time: Time,
    color: Color,
    timer: Duration,
    fruit: usize,
}
impl Default for State {
    fn default() -> Self {
        let day = |d| Date::new(2027, 3, d).unwrap_or_default();
        State {
            day: day(18),
            reminder: None,
            until: Some(Time::hm(17, 30)),
            trip: DateRange::new(day(9), day(20)),
            time: Time::new(9, 41, 0).unwrap_or_default(),
            color: Color::hex(0x5E5CE6),
            timer: Duration::from_secs(25 * 60),
            fruit: 2,
        }
    }
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let fruit = ["Apple", "Banana", "Cherry", "Fig", "Lemon", "Mango", "Pear"];
    cards(vec![
        card("Trip", cx, calendar(bind!(app.pickers.trip))),
        card(
            "Appointment",
            cx,
            column((
                setting("Date", date_picker(bind!(app.pickers.day)).label("Date")),
                setting("Time", time_picker(bind!(app.pickers.time)).label("Time")),
                setting("Reminder", date_picker(bind!(app.pickers.reminder)).label("Reminder").placeholder("Never")),
                setting("Until", time_picker(bind!(app.pickers.until)).label("Until")),
                setting("Colour", color_well(bind!(app.pickers.color)).label("Colour").with_opacity()),
                divider(),
                text("Type digits, use the arrow keys, or open the calendar.").footnote().secondary(),
            ))
            .gap(10.0)
            .items(Align::Stretch),
        ),
        card("Colour", cx, color_panel(bind!(app.pickers.color)).fill_width()),
        card("Timer", cx, duration_wheel(bind!(app.pickers.timer))),
        card("Fruit of the day", cx, wheel_picker(fruit, bind!(app.pickers.fruit)).label("Fruit")),
    ])
}
