//! Names and conventions for showing dates.

use std::cell::RefCell;
use std::rc::Rc;

use super::{Date, Time, Weekday};
use crate::Locale;
use crate::fold::fold;
use crate::locale::local_digits;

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
/// drums. [`Locale`] knows those of many languages and regions, and the default here is
/// American English.
///
/// For a language that is missing there, set it for the whole app with
/// [`DateLocale::set_default`], or for one component with its `locale` method:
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
///
/// # Patterns
///
/// `d` is the day, `M` the month as a number, `MMM` its short and `MMMM` its full name, `y`
/// the year, `EEEE` the weekday, `H` the hour of 24, `h` that of twelve, `mm` the minute and
/// `a` stands for [`am`](DateLocale::am) or [`pm`](DateLocale::pm). `dd`, `MM`, `HH` and `hh`
/// have at least two digits. Letters between `'` are kept. A pattern that is empty follows
/// from [`order`](DateLocale::order).
#[derive(Clone, Debug, PartialEq)]
pub struct DateLocale {
    /// January to December.
    pub months: [String; 12],
    /// The same after a day, where that makes a difference, as in `31 января`. Otherwise empty.
    pub months_after_day: [String; 12],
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
    /// The pattern of [`DateLocale::format_long`].
    pub long: String,
    /// The pattern of [`DateLocale::format_short`], also for date fields.
    pub short: String,
    /// The pattern of a date without names.
    pub numeric: String,
    /// The pattern of the title of a calendar.
    pub month_and_year: String,
    /// The pattern of a time on a clock with twelve hours.
    pub twelve_hours: String,
    /// The pattern of a time on a clock with 24 hours.
    pub twenty_four_hours: String,
    /// The digit zero in the script of the language, such as `٠`.
    pub zero: char,
    /// Whether hours go from 1 to 12.
    pub hour12: bool,
    /// Marks the hours before noon.
    pub am: String,
    /// Marks the hours after noon.
    pub pm: String,
    /// What screen readers call the day in a date field.
    pub day: String,
    /// What screen readers call the month.
    pub month: String,
    /// What screen readers call the year.
    pub year: String,
    /// What screen readers call the hours in a time field.
    pub hour: String,
    /// What screen readers call the minutes.
    pub minute: String,
    /// What screen readers call the seconds.
    pub second: String,
    /// What screen readers call the half of the day.
    pub period: String,
    /// What screen readers call the arrow to the month before.
    pub previous: String,
    /// What screen readers call the arrow to the month after.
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
            months_after_day: Default::default(),
            short_months: words("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec"),
            weekdays: words("Monday Tuesday Wednesday Thursday Friday Saturday Sunday"),
            short_weekdays: words("Mon Tue Wed Thu Fri Sat Sun"),
            week_start: Weekday::Sunday,
            order: DateOrder::MonthDayYear,
            long: String::new(),
            short: String::new(),
            numeric: String::new(),
            month_and_year: "MMMM y".into(),
            twelve_hours: "h:mm a".into(),
            twenty_four_hours: "HH:mm".into(),
            zero: '0',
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
    /// What the app has set itself.
    static OWN: RefCell<Option<Rc<DateLocale>>> = const { RefCell::new(None) };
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
    /// Used from now on by components that are not given a locale, instead of the one that
    /// belongs to [`Locale::shared`]. Call it from the interface thread, before building views.
    pub fn set_default(self) {
        OWN.set(Some(Rc::new(self)));
    }
    /// The locale in use where none is given.
    pub fn shared() -> Rc<DateLocale> {
        OWN.with_borrow(Clone::clone).unwrap_or_else(|| Locale::shared().dates().clone())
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
        self.format(self.pattern(Pattern::Long), d, Time::MIDNIGHT)
    }
    /// `Jan 31, 2026`
    pub fn format_short(&self, d: Date) -> String {
        self.format(self.pattern(Pattern::Short), d, Time::MIDNIGHT)
    }
    /// `1/31/2026`
    pub fn format_numeric(&self, d: Date) -> String {
        self.format(self.pattern(Pattern::Numeric), d, Time::MIDNIGHT)
    }
    /// `January 2026`
    pub fn format_month(&self, d: Date) -> String {
        self.format(&self.month_and_year, d, Time::MIDNIGHT)
    }
    /// `5:30 PM` or `17:30`, with seconds only if there are any.
    pub fn format_time(&self, t: Time) -> String {
        let pattern = self.time_pattern(self.hour12, t.second() > 0);
        self.format(&pattern, Date::default(), t)
    }

    /// A pattern, or what follows from the order if there is none.
    pub(super) fn pattern(&self, p: Pattern) -> &str {
        use DateOrder::*;
        let own = match p {
            Pattern::Long => &self.long,
            Pattern::Short => &self.short,
            Pattern::Numeric => &self.numeric,
        };
        if !own.is_empty() {
            return own;
        }
        match (p, self.order) {
            (Pattern::Long, MonthDayYear) => "EEEE, MMMM d, y",
            (Pattern::Long, DayMonthYear) => "EEEE, d MMMM y",
            (Pattern::Long, YearMonthDay) => "EEEE, y MMMM d",
            (Pattern::Short, MonthDayYear) => "MMM d, y",
            (Pattern::Short, DayMonthYear) => "d MMM y",
            (Pattern::Numeric, MonthDayYear) => "MM/dd/y",
            (Pattern::Numeric, DayMonthYear) => "dd/MM/y",
            (_, YearMonthDay) => "y-MM-dd",
        }
    }
    pub(super) fn time_pattern(&self, hour12: bool, seconds: bool) -> String {
        let p = if hour12 { &self.twelve_hours } else { &self.twenty_four_hours };
        if !seconds {
            return p.clone();
        }
        // The same sign as between hours and minutes.
        let colon = p.split(['h', 'H']).next_back().and_then(|rest| rest.split("mm").next()).unwrap_or(":");
        p.replace("mm", &format!("mm{colon}ss"))
    }
    fn format(&self, pattern: &str, d: Date, t: Time) -> String {
        let pieces = pieces(pattern);
        let after_day = pieces.iter().any(|p| matches!(p, Piece::Value('d', _)));
        let write = |p: Piece| match p {
            Piece::Text(t) => t,
            Piece::Value('M', 3) => self.short_months[d.month() as usize - 1].clone(),
            Piece::Value('M', 4) if after_day && !self.months_after_day[0].is_empty() => {
                self.months_after_day[d.month() as usize - 1].clone()
            }
            Piece::Value('M', 4) => self.month(d).to_owned(),
            Piece::Value('E', _) => self.weekday(d).to_owned(),
            Piece::Value('a', _) => if t.is_pm() { &self.pm } else { &self.am }.clone(),
            Piece::Value(c, digits) => {
                let v = match c {
                    'd' => d.day() as i32,
                    'M' => d.month() as i32,
                    'y' => d.year(),
                    'h' => t.hour12() as i32,
                    'H' => t.hour() as i32,
                    'm' => t.minute() as i32,
                    _ => t.second() as i32,
                };
                self.digits(format!("{v:0digits$}"))
            }
        };
        pieces.into_iter().map(write).collect()
    }
    /// The number in the digits of the language.
    pub(crate) fn digits(&self, n: impl std::fmt::Display) -> String {
        local_digits(&n.to_string(), self.zero)
    }

    /// Reads a date as people write it here, with numbers or with the name of the month, or
    /// as in `2026-01-31`.
    pub(crate) fn parse_date(&self, text: &str) -> Option<Date> {
        let text = fold(text);
        if let Ok(d) = text.trim().parse() {
            return Some(d);
        }
        let mut numbers = text.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty());
        let mut next = || numbers.next()?.parse::<i32>().ok();
        // The longest name, because some contain others, such as červen in července, and the last
        // of those, because mar is a day before it is a month in Spanish.
        let names =
            [&self.months, &self.months_after_day, &self.short_months].into_iter().flat_map(|l| l.iter().zip(1..));
        let found = names.filter_map(|(name, month)| {
            let name = fold(name);
            let name = Some(name.trim_matches('.')).filter(|n| !n.is_empty())?;
            Some(((name.len(), text.rfind(name)?), month))
        });
        let month = found.max().map(|(_, month)| month);
        let month = month.filter(|_| !self.months[0].contains(|c: char| c.is_ascii_digit()));
        let parts = (next()?, next()?);
        let (y, m, d) = match (month, self.order) {
            (Some(m), _) if parts.0 > 31 => (parts.0, m, parts.1),
            (Some(m), DateOrder::YearMonthDay) if parts.1 <= 31 => (parts.0, m, parts.1),
            (Some(m), _) => (parts.1, m, parts.0),
            (None, _) if parts.0 > 31 => (parts.0, parts.1, next()?),
            (None, DateOrder::YearMonthDay) => (parts.0, parts.1, next()?),
            (None, DateOrder::MonthDayYear) => (next()?, parts.0, parts.1),
            (None, DateOrder::DayMonthYear) => (next()?, parts.1, parts.0),
        };
        if numbers.next().is_some() {
            return None;
        }
        Date::new(if y < 100 { 2000 + y } else { y }, u8::try_from(m).ok()?, u8::try_from(d).ok()?)
    }
    /// Reads a time as people write it here, such as `5:30 PM`, `17.30` or `5 pm`.
    pub(crate) fn parse_time(&self, text: &str) -> Option<Time> {
        let text = fold(text);
        let says = |own: &str, latin: &str| !own.is_empty() && text.contains(&fold(own)) || text.contains(latin);
        let (am, pm) = (says(&self.am, "am"), says(&self.pm, "pm"));
        let numbers = text.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty());
        let numbers = numbers.map(|n| n.parse().ok()).collect::<Option<Vec<u8>>>()?;
        let (h, m, s) = match numbers[..] {
            [h] if am || pm => (h, 0, 0),
            [h, m] => (h, m, 0),
            [h, m, s] => (h, m, s),
            _ => return None,
        };
        let h = if am != pm && h <= 12 { h % 12 + 12 * pm as u8 } else { h };
        Time::new(h, m, s)
    }
}

/// Which of the patterns for dates.
#[derive(Clone, Copy)]
pub(super) enum Pattern {
    Long,
    Short,
    Numeric,
}

/// A part of a pattern.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Piece {
    /// The letter and how often it is there.
    Value(char, usize),
    Text(String),
}
pub(super) fn pieces(pattern: &str) -> Vec<Piece> {
    let mut all = Vec::new();
    let mut quoted = false;
    for c in pattern.chars() {
        if c == '\'' {
            quoted = !quoted;
            continue;
        }
        let is_value = !quoted && "dMyEaHhms".contains(c);
        match all.last_mut() {
            Some(Piece::Value(last, n)) if is_value && *last == c => *n += 1,
            Some(Piece::Text(t)) if !is_value => t.push(c),
            _ if is_value => all.push(Piece::Value(c, 1)),
            _ => all.push(Piece::Text(c.into())),
        }
    }
    all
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
            assert_eq!(l.parse_date(&l.format_long(d)), Some(d));
            assert_eq!(l.parse_date(&l.format_short(d)), Some(d));
            assert_eq!(l.parse_date("2026/1/31"), Some(d));
            for t in ["", "31", "January", "1/2", "13/13/2026", "2026-02-30", "99999999999/1/1"] {
                assert_eq!(l.parse_date(t), None, "{t:?}");
            }
        }
        assert_eq!(us.parse_date("2/3/26"), date(2026, 2, 3));
        assert_eq!(day_first.parse_date("2.3.2026"), date(2026, 3, 2));
        assert_eq!(day_first.parse_date("٣١/١/٢٠٢٦"), Some(d));
        let spanish = Locale::new("es").dates().clone();
        assert_eq!(spanish.parse_date("mar 5 ene 2027"), date(2027, 1, 5));
        for (t, h, m, s) in [
            ("5:30 PM", 17, 30, 0),
            ("12:05 am", 0, 5, 0),
            ("17.30", 17, 30, 0),
            ("5 pm", 17, 0, 0),
            ("9:08:07", 9, 8, 7),
        ] {
            assert_eq!(us.parse_time(t), Time::new(h, m, s), "{t:?}");
        }
        for t in ["", "5", "noon", "25:00", "1:2:3:4", "5:300"] {
            assert_eq!(us.parse_time(t), None, "{t:?}");
        }
    }
}
