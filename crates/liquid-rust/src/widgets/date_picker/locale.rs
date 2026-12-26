//! Names and conventions for showing dates.

use std::cell::RefCell;
use std::rc::Rc;

use super::{Date, Time, Weekday};

/// The order in which the parts of a date are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateOrder {
    /// As in 1/31/2026.
    #[default]
    MonthDayYear,
    /// As in 31/1/2026.
    DayMonthYear,
    /// Digits only, such as `2026-01-31`.
    YearMonthDay,
}

/// Names and conventions of a language, used by calendars, date fields and time
/// drums. The default is American English.
///
/// Set it once for the whole app with [`DateLocale::set_default`], or for one
/// component with its `locale` method:
///
/// ```
/// use liquid_rust::{DateLocale, DateOrder, Weekday};
///
/// let danish = DateLocale {
///     months: "januar februar marts april maj juni juli august september oktober november december"
///         .split(' ').map(String::from).collect::<Vec<_>>().try_into().unwrap(),
///     week_start: Weekday::Monday,
///     order: DateOrder::DayMonthYear,
///     hour12: false,
///     ..DateLocale::default()
/// };
/// danish.set_default();
/// # DateLocale::default().set_default();
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct DateLocale {
    /// January to December.
    pub months: [String; 12],
    /// For date fields, where space is short.
    pub short_months: [String; 12],
    /// From Monday to Sunday.
    pub weekdays: [String; 7],
    /// Column titles of the calendar, from Monday to Sunday.
    pub short_weekdays: [String; 7],
    /// The first column of calendars.
    pub week_start: Weekday,
    /// The order of day, month and year.
    pub order: DateOrder,
    /// Whether hours go from 1 to 12.
    pub hour12: bool,
    /// Marks the hours before noon.
    pub am: String,
    /// Marks the hours after noon.
    pub pm: String,
    /// What screen readers call the parts of a time.
    pub hour: String,
    pub minute: String,
    pub second: String,
    pub period: String,
    /// What screen readers call the arrows of the calendar.
    pub previous: String,
    pub next: String,
}

fn words<const N: usize>(s: &str) -> [String; N] {
    let mut w = s.split(' ');
    std::array::from_fn(|_| w.next().unwrap_or_default().to_owned())
}

impl Default for DateLocale {
    fn default() -> Self {
        DateLocale {
            months: words("January February March April May June July August September October November December"),
            short_months: words("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec"),
            weekdays: words("Monday Tuesday Wednesday Thursday Friday Saturday Sunday"),
            short_weekdays: words("Mon Tue Wed Thu Fri Sat Sun"),
            week_start: Weekday::Sunday,
            order: DateOrder::MonthDayYear,
            hour12: true,
            am: "AM".into(),
            pm: "PM".into(),
            hour: "Hour".into(),
            minute: "Minute".into(),
            second: "Second".into(),
            period: "AM or PM".into(),
            previous: "Previous".into(),
            next: "Next".into(),
        }
    }
}

thread_local! {
    static SHARED: RefCell<Rc<DateLocale>> = RefCell::new(Rc::default());
}

impl DateLocale {
    /// English names with the day first, weeks from Monday and 24 hours.
    pub fn international() -> Self {
        DateLocale {
            week_start: Weekday::Monday,
            order: DateOrder::DayMonthYear,
            hour12: false,
            ..DateLocale::default()
        }
    }
    /// Used from now on by components that are not given a locale. Call it from the
    /// interface thread, before building views.
    pub fn set_default(self) {
        SHARED.set(Rc::new(self));
    }
    /// The locale in use where none is given.
    pub fn shared() -> Rc<DateLocale> {
        SHARED.with_borrow(Rc::clone)
    }

    /// The full name of the month.
    pub fn month(&self, d: Date) -> &str {
        &self.months[d.month() as usize - 1]
    }
    /// The full name of the weekday.
    pub fn weekday(&self, d: Date) -> &str {
        &self.weekdays[d.weekday().index()]
    }
    /// `Saturday, January 31, 2026`
    pub fn format_long(&self, d: Date) -> String {
        let (w, m, day, y) = (self.weekday(d), self.month(d), d.day(), d.year());
        match self.order {
            DateOrder::MonthDayYear => format!("{w}, {m} {day}, {y}"),
            DateOrder::DayMonthYear => format!("{w}, {day} {m} {y}"),
            DateOrder::YearMonthDay => format!("{w}, {y} {m} {day}"),
        }
    }
    /// `Jan 31, 2026`
    pub fn format_short(&self, d: Date) -> String {
        let (m, day, y) = (&self.short_months[d.month() as usize - 1], d.day(), d.year());
        match self.order {
            DateOrder::MonthDayYear => format!("{m} {day}, {y}"),
            DateOrder::DayMonthYear => format!("{day} {m} {y}"),
            DateOrder::YearMonthDay => d.to_string(),
        }
    }
    /// `5:30 PM` or `17:30`, with seconds only if there are any.
    pub fn format_time(&self, t: Time) -> String {
        if !self.hour12 {
            return t.to_string();
        }
        let half = if t.is_pm() { &self.pm } else { &self.am };
        let seconds = if t.second() > 0 { format!(":{:02}", t.second()) } else { String::new() };
        format!("{}:{:02}{seconds} {half}", t.hour12(), t.minute())
    }
}
