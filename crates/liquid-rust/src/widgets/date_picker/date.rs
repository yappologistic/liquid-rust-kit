//! Calendar dates and times of day, just enough for pickers and small apps.
//!
//! Dates follow the proleptic Gregorian calendar: today's leap year rule is applied to
//! all years. Arithmetic never fails; it stops at [`Date::MIN`] and [`Date::MAX`].

use std::fmt;
use std::str::FromStr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: i64 = 86_400;

/// A day of the week.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}
impl Weekday {
    /// All days, starting with Monday.
    pub const ALL: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];
    /// Days from Monday, `0..=6`.
    pub fn index(self) -> usize {
        self as usize
    }
    /// Days from `start` forward to this weekday, `0..=6`.
    pub fn days_after(self, start: Weekday) -> usize {
        (self.index() + 7 - start.index()) % 7
    }
}

/// A day in the calendar. As text it is written like `2026-03-01`.
///
/// ```
/// # use liquid_rust::*;
/// let day: Date = "2026-01-31".parse().unwrap();
/// assert_eq!(day.add_months(1).to_string(), "2026-02-28");
/// assert_eq!(day.weekday(), Weekday::Saturday);
/// assert!(day < Date::new(2026, 2, 1).unwrap());
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

impl Date {
    /// The first day of the year -9999.
    pub const MIN: Date = Date { year: -9999, month: 1, day: 1 };
    /// The last day of the year 9999.
    pub const MAX: Date = Date { year: 9999, month: 12, day: 31 };

    /// `None` if there is no such day, such as 30 February.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        let ok = (-9999..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=days_in_month(year, month)).contains(&day);
        ok.then_some(Date { year, month, day })
    }
    /// Moves every part to the nearest valid value, so 31 February becomes the last day
    /// of February.
    pub fn clamped(year: i32, month: u8, day: u8) -> Date {
        let year = year.clamp(-9999, 9999);
        let month = month.clamp(1, 12);
        Date { year, month, day: day.clamp(1, days_in_month(year, month)) }
    }
    /// The current day in local time.
    pub fn today() -> Date {
        DateTime::now().date
    }
    /// From -9999 to 9999. The year 0 comes before the year 1.
    pub fn year(self) -> i32 {
        self.year
    }
    /// `1..=12`
    pub fn month(self) -> u8 {
        self.month
    }
    /// `1..=31`
    pub fn day(self) -> u8 {
        self.day
    }

    /// Days since 1 January 1970.
    pub fn to_days(self) -> i64 {
        // Years start in March here, which puts the leap day at the end.
        let (m, d) = (self.month as i64, self.day as i64);
        let y = self.year as i64 - (m <= 2) as i64;
        let era = y.div_euclid(400);
        let year_of_era = y.rem_euclid(400);
        let day_of_year = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
        era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year - 719_468
    }
    /// The inverse of [`Date::to_days`].
    pub fn from_days(days: i64) -> Date {
        let z = days.clamp(Date::MIN.to_days(), Date::MAX.to_days()) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = (mp + 2) % 12 + 1;
        let year = era * 400 + yoe + (month <= 2) as i64;
        Date { year: year as i32, month: month as u8, day: (doy - (153 * mp + 2) / 5 + 1) as u8 }
    }
    /// The day `n` days later, or earlier if negative. Stops at the ends of the calendar.
    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.to_days().saturating_add(n))
    }
    /// Keeps the day of the month if possible: one month after 31 January is the last
    /// day of February.
    pub fn add_months(self, n: i32) -> Date {
        let m = self.month_index().saturating_add(n);
        match m {
            _ if m < Date::MIN.month_index() => Date::MIN,
            _ if m > Date::MAX.month_index() => Date::MAX,
            _ => Date::clamped(m.div_euclid(12), m.rem_euclid(12) as u8 + 1, self.day),
        }
    }
    /// The same day `n` years later. February 29 becomes 28 where needed.
    pub fn add_years(self, n: i32) -> Date {
        self.add_months(n.saturating_mul(12))
    }
    /// Whole days from `earlier` to this day.
    pub fn days_since(self, earlier: Date) -> i64 {
        self.to_days() - earlier.to_days()
    }
    /// The day of the week.
    pub fn weekday(self) -> Weekday {
        // 1 January 1970 was a Thursday.
        Weekday::ALL[(self.to_days() + 3).rem_euclid(7) as usize]
    }
    /// The first day of the same month.
    pub fn first_of_month(self) -> Date {
        Date { day: 1, ..self }
    }
    /// The last day of the same month.
    pub fn last_of_month(self) -> Date {
        Date { day: days_in_month(self.year, self.month), ..self }
    }
    /// Combines the date with a time.
    pub fn at(self, time: Time) -> DateTime {
        DateTime { date: self, time }
    }
    /// Counts months across years, so that differences and paging are simple.
    pub(super) fn month_index(self) -> i32 {
        self.year * 12 + self.month as i32 - 1
    }
}
impl Default for Date {
    /// 1 January 1970.
    fn default() -> Self {
        Date::from_days(0)
    }
}
/// `2026-01-31`
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.year < 0 { "-" } else { "" };
        write!(f, "{sign}{:04}-{:02}-{:02}", self.year.abs(), self.month, self.day)
    }
}
impl fmt::Debug for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
/// The text was not a valid ISO 8601 date or time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseDateError;
impl fmt::Display for ParseDateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a valid date or time")
    }
}
impl std::error::Error for ParseDateError {}

/// Splits `text` into exactly `N` numbers without signs.
fn numbers<const N: usize>(text: &str, separator: char) -> Option<[u32; N]> {
    let mut out = [0; N];
    let mut parts = text.split(separator);
    for o in &mut out {
        let p = parts.next().filter(|p| (1..=4).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))?;
        *o = p.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}
impl FromStr for Date {
    type Err = ParseDateError;
    /// Accepts `2026-01-31`.
    fn from_str(s: &str) -> Result<Self, ParseDateError> {
        let s = s.trim();
        let (sign, s) = s.strip_prefix('-').map_or((1, s), |s| (-1, s));
        let [y, m, d] = numbers(s, '-').ok_or(ParseDateError)?;
        let small = |v: u32| u8::try_from(v).map_err(|_| ParseDateError);
        Date::new(sign * y as i32, small(m)?, small(d)?).ok_or(ParseDateError)
    }
}

/// Whether February has 29 days.
///
/// ```
/// # use liquid_rust::*;
/// assert!(is_leap_year(2028));
/// ```
pub fn is_leap_year(year: i32) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}
/// Days in a month, given as `1..=12`. Other values count as December.
///
/// ```
/// # use liquid_rust::*;
/// assert_eq!(days_in_month(2028, 2), 29);
/// ```
pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 => 28 + is_leap_year(year) as u8,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A time of day without a date, to the second.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Time {
    hour: u8,
    minute: u8,
    second: u8,
}
impl Time {
    /// The start of the day, 00:00.
    pub const MIDNIGHT: Time = Time { hour: 0, minute: 0, second: 0 };
    /// 23:59:59
    pub const MAX: Time = Time { hour: 23, minute: 59, second: 59 };

    /// `None` if there is no such time.
    pub fn new(hour: u8, minute: u8, second: u8) -> Option<Time> {
        (hour < 24 && minute < 60 && second < 60).then_some(Time { hour, minute, second })
    }
    /// Hours and minutes, each limited to its largest value.
    pub fn hm(hour: u8, minute: u8) -> Time {
        Time { hour: hour.min(23), minute: minute.min(59), second: 0 }
    }
    /// `0..=23`
    pub fn hour(self) -> u8 {
        self.hour
    }
    /// From 0 to 59.
    pub fn minute(self) -> u8 {
        self.minute
    }
    /// From 0 to 59.
    pub fn second(self) -> u8 {
        self.second
    }
    /// The hour on a twelve-hour clock, `1..=12`.
    pub fn hour12(self) -> u8 {
        (self.hour + 11) % 12 + 1
    }
    /// Whether it is noon or later.
    pub fn is_pm(self) -> bool {
        self.hour >= 12
    }
    /// Seconds since midnight.
    pub fn to_seconds(self) -> u32 {
        self.hour as u32 * 3600 + self.minute as u32 * 60 + self.second as u32
    }
    /// The time this many seconds after midnight. Wraps around at midnight.
    pub fn from_seconds(s: i64) -> Time {
        let s = s.rem_euclid(DAY);
        Time { hour: (s / 3600) as u8, minute: (s / 60 % 60) as u8, second: (s % 60) as u8 }
    }
    /// Wraps around at midnight.
    pub fn add_seconds(self, s: i64) -> Time {
        Time::from_seconds(self.to_seconds() as i64 + s % DAY)
    }
    /// Wraps around at midnight.
    pub fn add_minutes(self, m: i64) -> Time {
        self.add_seconds(m % (DAY / 60) * 60)
    }
}
/// `09:05`, with seconds only if there are any.
impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)?;
        if self.second > 0 { write!(f, ":{:02}", self.second) } else { Ok(()) }
    }
}
impl fmt::Debug for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }
}
impl FromStr for Time {
    type Err = ParseDateError;
    /// Accepts `17:30` and `17:30:15`.
    fn from_str(s: &str) -> Result<Self, ParseDateError> {
        let s = s.trim();
        let [h, m, sec] = numbers(s, ':')
            .or_else(|| numbers(s, ':').map(|[h, m]| [h, m, 0]))
            .filter(|n| n.iter().all(|v| *v < 60))
            .ok_or(ParseDateError)?;
        Time::new(h as u8, m as u8, sec as u8).ok_or(ParseDateError)
    }
}

/// A day and a time of day, without a time zone. The parts can be bound to pickers
/// directly: `date_picker(bind!(app.start.date))`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DateTime {
    /// The day.
    pub date: Date,
    /// The time of day.
    pub time: Time,
}
impl DateTime {
    /// Combines a date and a time.
    pub fn new(date: Date, time: Time) -> DateTime {
        DateTime { date, time }
    }
    /// The current moment in local time.
    pub fn now() -> DateTime {
        DateTime::now_at(UtcOffset::local())
    }
    /// The current time in UTC.
    pub fn now_utc() -> DateTime {
        DateTime::now_at(UtcOffset::UTC)
    }
    /// The current time at an offset from UTC.
    pub fn now_at(offset: UtcOffset) -> DateTime {
        let since = |t: SystemTime| match t.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        };
        DateTime::from_unix(since(SystemTime::now()), offset)
    }
    /// Converts seconds since the start of 1970 in UTC to the time shown at `offset`.
    pub fn from_unix(seconds: i64, offset: UtcOffset) -> DateTime {
        let s = seconds.saturating_add(offset.minutes() as i64 * 60);
        DateTime { date: Date::from_days(s.div_euclid(DAY)), time: Time::from_seconds(s) }
    }
    /// The inverse of [`DateTime::from_unix`].
    pub fn to_unix(self, offset: UtcOffset) -> i64 {
        self.date.to_days() * DAY + self.time.to_seconds() as i64 - offset.minutes() as i64 * 60
    }
    /// The time `s` seconds later, on another day if need be.
    pub fn add_seconds(self, s: i64) -> DateTime {
        DateTime::from_unix(self.to_unix(UtcOffset::UTC).saturating_add(s), UtcOffset::UTC)
    }
    /// The time `m` minutes later, on another day if need be.
    pub fn add_minutes(self, m: i64) -> DateTime {
        self.add_seconds(m.saturating_mul(60))
    }
}
/// `2026-01-31T09:05`
impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}T{}", self.date, self.time)
    }
}
impl FromStr for DateTime {
    type Err = ParseDateError;
    /// Accepts `2026-01-31T17:30`, also with a space instead of the `T`.
    fn from_str(s: &str) -> Result<Self, ParseDateError> {
        let (d, t) = s.trim().split_once(['T', ' ']).ok_or(ParseDateError)?;
        Ok(DateTime { date: d.parse()?, time: t.parse()? })
    }
}

/// How far local time is ahead of UTC.
///
/// [`Date::today`] and [`DateTime::now`] follow the time zone of the system, unless the
/// app sets another one:
///
/// ```
/// use liquid_rust::{Date, UtcOffset};
///
/// UtcOffset::from_minutes(2 * 60).set_local(); // from a setting of the app
/// let today = Date::today();
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct UtcOffset(i32);

/// What the app has set.
static LOCAL: AtomicI32 = AtomicI32::new(ASK);
/// Stands for asking the system.
const ASK: i32 = i32::MIN;

impl UtcOffset {
    /// No offset.
    pub const UTC: UtcOffset = UtcOffset(0);
    /// Positive values are east of Greenwich. Limited to 18 hours either way.
    pub fn from_minutes(m: i32) -> UtcOffset {
        UtcOffset(m.clamp(-18 * 60, 18 * 60))
    }
    /// Minutes ahead of UTC.
    pub fn minutes(self) -> i32 {
        self.0
    }
    /// Uses this offset for "now" and "today" in the whole app instead of the system's.
    pub fn set_local(self) {
        LOCAL.store(self.0, Ordering::Relaxed);
    }
    /// What [`set_local`](UtcOffset::set_local) was given, or what applies at this moment
    /// in the time zone of the system, with daylight saving time.
    pub fn local() -> UtcOffset {
        match LOCAL.load(Ordering::Relaxed) {
            ASK => UtcOffset::from_minutes(system_offset().unwrap_or(0)),
            m => UtcOffset(m),
        }
    }
}

/// Minutes between UTC and the system's local time.
#[cfg(unix)]
fn system_offset() -> Option<i32> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let now = libc::time_t::try_from(now).ok()?;
    // SAFETY: zeros are a valid `tm`, both pointers are valid for the call, and this is the
    // variant of the function that shares nothing between threads.
    let (tm, ok) = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let ok = !libc::localtime_r(&now, &mut tm).is_null();
        (tm, ok)
    };
    ok.then_some((tm.tm_gmtoff / 60) as i32)
}
#[cfg(windows)]
fn system_offset() -> Option<i32> {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: zeros are a valid value for the function to write over.
    let (zone, season) = unsafe {
        let mut zone: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let season = GetTimeZoneInformation(&mut zone);
        (zone, season)
    };
    // It tells how far UTC is ahead, and how much each season adds to that.
    match season {
        0 => Some(-zone.Bias),
        1 => Some(-(zone.Bias + zone.StandardBias)),
        2 => Some(-(zone.Bias + zone.DaylightBias)),
        _ => None,
    }
}
#[cfg(not(any(unix, windows)))]
fn system_offset() -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u8, d: u8) -> Date {
        Date::new(y, m, d).unwrap()
    }

    #[test]
    fn every_day_of_the_whole_range_follows_the_previous_one() {
        // Counts with the plain rules and compares with the closed formulas.
        let (mut y, mut m, mut day) = (-9999, 1, 1);
        let mut weekday = Date::MIN.weekday().index();
        let mut prev = None;
        for n in Date::MIN.to_days()..=Date::MAX.to_days() {
            let x = Date::from_days(n);
            assert_eq!((x.year, x.month, x.day), (y, m, day));
            assert_eq!(x.to_days(), n);
            assert_eq!(x.weekday().index(), weekday);
            assert!(prev < Some(x), "ordered like the calendar");
            prev = Some(x);
            weekday = (weekday + 1) % 7;
            day += 1;
            if day > days_in_month(y, m) {
                (day, m) = (1, m + 1);
            }
            if m > 12 {
                (m, y) = (1, y + 1);
            }
        }
        assert_eq!(prev, Some(Date::MAX));
    }

    #[test]
    fn known_days() {
        assert_eq!(d(1970, 1, 1).to_days(), 0);
        assert_eq!(d(2000, 2, 29).to_days(), 11_016);
        assert_eq!(d(2026, 12, 26).weekday(), Weekday::Saturday);
        assert_eq!(d(1582, 10, 15).weekday(), Weekday::Friday);
        assert!(is_leap_year(2024) && is_leap_year(2000) && is_leap_year(0));
        assert!(!is_leap_year(1900) && !is_leap_year(2026));
        assert!(
            Date::new(2023, 2, 29).is_none() && Date::new(2023, 13, 1).is_none() && Date::new(2023, 1, 0).is_none()
        );
        assert_eq!(Weekday::Monday.days_after(Weekday::Sunday), 1);
        assert_eq!(Weekday::Sunday.days_after(Weekday::Monday), 6);
    }

    #[test]
    fn adding_months_is_reversible_away_from_month_ends() {
        for start in (-800_000..800_000).step_by(997).map(Date::from_days) {
            for n in [-1200, -13, -1, 0, 1, 11, 12, 25, 4801] {
                let e = start.add_months(n);
                assert_eq!(e.month_index() - start.month_index(), n);
                assert_eq!(e.day, start.day.min(days_in_month(e.year, e.month)));
                if start.day <= 28 {
                    assert_eq!(e.add_months(-n), start);
                }
            }
        }
        assert_eq!(d(2024, 1, 31).add_months(1), d(2024, 2, 29));
        assert_eq!(d(2024, 2, 29).add_years(1), d(2025, 2, 28));
    }

    #[test]
    fn arithmetic_stops_at_the_ends() {
        assert_eq!(Date::MAX.add_days(i64::MAX), Date::MAX);
        assert_eq!(Date::MIN.add_days(i64::MIN), Date::MIN);
        assert_eq!(Date::MAX.add_months(i32::MAX), Date::MAX);
        assert_eq!(Date::MIN.add_years(i32::MIN), Date::MIN);
        assert_eq!(DateTime::default().add_seconds(i64::MAX).date, Date::MAX);
        assert_eq!(Date::clamped(2023, 2, 31), d(2023, 2, 28));
        assert_eq!(Date::clamped(i32::MAX, 0, 0), d(9999, 1, 1));
        assert_eq!(Time::hm(99, 99), Time::new(23, 59, 0).unwrap());
    }

    #[test]
    fn times_wrap_and_split() {
        for s in 0..DAY {
            let t = Time::from_seconds(s);
            assert_eq!(t.to_seconds() as i64, s);
            assert_eq!(t.add_seconds(DAY * 3 + 5).to_seconds() as i64, (s + 5) % DAY);
            assert_eq!(t.hour12() as i64 % 12 + 12 * t.is_pm() as i64, s / 3600);
        }
        assert_eq!(Time::MIDNIGHT.hour12(), 12);
        assert_eq!(Time::MIDNIGHT.add_minutes(-1), Time::hm(23, 59));
        assert!(Time::new(24, 0, 0).is_none());
    }

    #[test]
    fn unix_time_round_trips_at_any_offset() {
        for s in (-90_000_000_000..90_000_000_000i64).step_by(1_234_567_891) {
            for o in [-720, -210, 0, 330, 845] {
                let o = UtcOffset::from_minutes(o);
                assert_eq!(DateTime::from_unix(s, o).to_unix(o), s);
            }
        }
        let t = DateTime::from_unix(0, UtcOffset::from_minutes(-60));
        assert_eq!(t.to_string(), "1969-12-31T23:00");
        assert!(DateTime::now_utc().date > d(2024, 1, 1));
    }

    #[test]
    #[cfg(unix)]
    fn local_time_is_the_time_of_the_system() {
        let out = std::process::Command::new("date").arg("+%z").output().unwrap();
        let z: i32 = String::from_utf8(out.stdout).unwrap().trim().parse().unwrap();
        assert_eq!(system_offset(), Some(z / 100 * 60 + z % 100));
        assert_eq!(UtcOffset::local().minutes(), z / 100 * 60 + z % 100);
    }

    #[test]
    fn text_round_trips_and_nonsense_is_refused() {
        for n in (-4_000_000..2_900_000).step_by(12_347) {
            let x = Date::from_days(n);
            assert_eq!(x.to_string().parse(), Ok(x));
        }
        assert_eq!("2026-01-31T17:30:09".parse::<DateTime>().unwrap().to_string(), "2026-01-31T17:30:09");
        for bad in ["", "-", "2026", "2026-02-30", "2026-1-1-1", "2026-+1-01", "99999-01-01", "ä-01-01", "2026-300-01"]
        {
            assert!(bad.parse::<Date>().is_err(), "{bad:?}");
        }
        for bad in ["", "24:00", "12", "12:60", "1:2:3:4", "12:300"] {
            assert!(bad.parse::<Time>().is_err(), "{bad:?}");
        }
    }
}
