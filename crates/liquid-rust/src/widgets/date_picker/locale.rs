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
    /// What screen readers call the parts of a date.
    pub day: String,
    pub month: String,
    pub year: String,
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
            day: "Day".into(),
            month: "Month".into(),
            year: "Year".into(),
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
    /// Reads a date the way people of this language write it: `1/31/2026`, `31. januar 2026` or
    /// `Saturday, January 31, 2026`, depending on the order and names.
    pub(super) fn read_date(&self, t: &str) -> Option<Date> {
        let mut month = None;
        let mut numbers = Vec::new();
        for w in t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
            let (named, w) = (|names: &[String; 12]| position(names, w), latin_digits(w));
            match (w.parse::<u32>(), named(&self.months).or_else(|| named(&self.short_months))) {
                (Ok(n), _) => numbers.push((n, w.len())),
                (_, Some(i)) => month = Some(i as u32 + 1),
                _ => {}
            }
        }
        let first = |n: &[(u32, usize)]| n[0].1 > 2 || self.order == DateOrder::YearMonthDay;
        let (y, m, d) = match (&numbers[..], month) {
            ([y, d], Some(m)) if first(&numbers) => (y, m, d),
            ([d, y], Some(m)) => (y, m, d),
            ([y, m, d], None) if first(&numbers) => (y, m.0, d),
            ([m, d, y], None) if self.order == DateOrder::MonthDayYear => (y, m.0, d),
            ([d, m, y], None) => (y, m.0, d),
            _ => return None,
        };
        let year = if y.1 <= 2 { 2000 + y.0 } else { y.0 };
        Date::new(year.try_into().ok()?, m.try_into().ok()?, d.0.try_into().ok()?)
    }
    /// Reads `5:30 PM`, `17.30` or `5 pm`.
    pub(super) fn read_time(&self, t: &str) -> Option<Time> {
        let t = latin_digits(&t.to_lowercase());
        let half = |name: &str| !name.is_empty() && t.contains(&name.to_lowercase());
        let (am, pm) = (half(&self.am) || t.contains("am"), half(&self.pm) || t.contains("pm"));
        let numbers = t.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty());
        let numbers = numbers.map(|n| n.parse().ok()).collect::<Option<Vec<u8>>>()?;
        let (h, m, s) = match numbers[..] {
            [h] if am || pm => (h, 0, 0),
            [h, m] => (h, m, 0),
            [h, m, s] => (h, m, s),
            _ => return None,
        };
        let h = if (am || pm) && (1..=12).contains(&h) { h % 12 + 12 * pm as u8 } else { h };
        Time::new(h, m, s)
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

fn position(names: &[String], w: &str) -> Option<usize> {
    names.iter().position(|n| n.to_lowercase() == w.to_lowercase())
}
/// The digits of other scripts, as they come from the keyboards for them, as `0` to `9`.
pub(super) fn latin_digits(t: &str) -> String {
    let digit = |c: char| {
        let zero = [0x660, 0x6f0, 0x966, 0x9e6, 0xe50, 0xff10].into_iter().find(|z| (*z..z + 10).contains(&(c as u32)));
        zero.and_then(|z| char::from_digit(c as u32 - z, 10)).unwrap_or(c)
    };
    t.chars().map(digit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_times_are_read_as_they_are_written() {
        let date = |y, m, d| Date::new(y, m, d);
        let us = DateLocale::default();
        let day_first = DateLocale::international();
        let year_first = DateLocale { order: DateOrder::YearMonthDay, ..DateLocale::default() };
        let d = date(2026, 1, 31).unwrap();
        for l in [&us, &day_first, &year_first] {
            assert_eq!(l.read_date(&l.format_long(d)), Some(d));
            assert_eq!(l.read_date(&l.format_short(d)), Some(d));
            assert_eq!(l.read_date("2026/1/31"), Some(d));
            for t in ["", "31", "January", "1/2", "13/13/2026", "2026-02-30", "99999999999/1/1"] {
                assert_eq!(l.read_date(t), None, "{t:?}");
            }
        }
        assert_eq!(us.read_date("2/3/26"), date(2026, 2, 3));
        assert_eq!(day_first.read_date("2.3.2026"), date(2026, 3, 2));
        assert_eq!(day_first.read_date("٣١/١/٢٠٢٦"), Some(d));
        for (t, h, m, s) in [
            ("5:30 PM", 17, 30, 0),
            ("12:05 am", 0, 5, 0),
            ("17.30", 17, 30, 0),
            ("5 pm", 17, 0, 0),
            ("9:08:07", 9, 8, 7),
        ] {
            assert_eq!(us.read_time(t), Time::new(h, m, s), "{t:?}");
        }
        for t in ["", "5", "noon", "25:00", "1:2:3:4", "5:300"] {
            assert_eq!(us.read_time(t), None, "{t:?}");
        }
    }
}
