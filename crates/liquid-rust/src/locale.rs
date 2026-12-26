//! Languages, and the customs of regions: which words, dates and numbers people expect.

use std::cell::RefCell;
use std::rc::Rc;

use crate::words::BUILT_IN_WORDS;
use crate::{DateLocale, DateOrder, LayoutDirection, Settings, SystemSettings, Weekday};

macro_rules! languages {
    ($($tag:literal)+) => { &[$(($tag, include_str!(concat!("locale/languages/", $tag, ".txt")))),+] };
}
/// What components say in each language besides English. Months, weekdays and patterns
/// follow the Unicode CLDR.
const LANGUAGES: &[(&str, &str)] = languages! {
    "ar" "cs" "da" "de" "es" "fa" "fi" "fr" "he" "hi" "hu" "id" "it" "ja" "ko" "nb" "nl" "pl" "pt" "pt-PT" "ru" "sv"
    "th" "tr" "uk" "vi" "zh-Hans" "zh-Hant"
};
/// One line for each region: its name, how dates are written, the signs before decimals and
/// between thousands, the clock and the first day of the week. `_` is a space. A 2 says that
/// numbers with four digits stay in one piece, an `i` that groups have two digits after the
/// first, as in India. Where people write differently in the region's second language, that
/// comes with a line of its own. Taken from the Unicode CLDR.
const REGIONS: &str = include_str!("locale/regions.txt");
/// Customs that people can live with everywhere.
const ANYWHERE: &str = "001";

/// A language with the customs of a region: the words that components bring themselves, and
/// how dates, times and numbers are written.
///
/// Views find the one in use in [`ViewCx::locale`](crate::ViewCx::locale), and everything
/// else gets it from [`Locale::shared`]. The language is one of those that the app says it
/// speaks, see [`App::languages`](crate::App::languages). The region is that of the user, so
/// an app in English writes `31 Jan 2026` and `1.234,5` in Germany.
///
/// ```
/// use liquid_rust::{Date, Locale};
///
/// let here = Locale::new("de-DE");
/// let day = Date::new(2026, 1, 31).unwrap();
/// assert_eq!(here.dates().format_long(day), "Samstag, 31. Januar 2026");
/// assert_eq!(here.number(1234.5, 2), "1.234,50");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Locale {
    language: String,
    /// The language that fonts are chosen by.
    pub(crate) fonts: String,
    region: String,
    dates: Rc<DateLocale>,
    numbers: Numbers,
    /// In the order of [`BUILT_IN_WORDS`]. Empty in English.
    words: Vec<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
struct Numbers {
    decimal: char,
    group: char,
    /// How many digits there have to be before the first separator.
    least: usize,
    /// Groups have two digits, except for the last one.
    pairs: bool,
    minus: &'static str,
    percent: String,
    zero: char,
}

thread_local! {
    static SHARED: RefCell<Rc<Locale>> = RefCell::new(Rc::default());
}

impl Default for Locale {
    /// American English.
    fn default() -> Self {
        Locale::new("en")
    }
}

impl Locale {
    /// The locale for a language tag, such as `de`, `de-AT` or `zh-Hant`. Without a region it
    /// is that of the country with the most speakers. Words are English if the toolkit does
    /// not know the language.
    pub fn new(tag: &str) -> Self {
        Self::with_region(tag, Tag::parse(tag).region.as_deref())
    }
    fn with_region(tag: &str, region: Option<&str>) -> Self {
        let t = Tag::parse(tag);
        let text = t.shipped();
        let get = |key: &str| line(text, key);
        let region = region.or(get("region")).unwrap_or(if t.language == "en" { "US" } else { ANYWHERE });
        let customs: Vec<_> = customs(&t.language, region).split(' ').collect();
        let [numeric, signs, clock, week] = customs[..] else { unreachable!("checked by a test") };

        // Arabic is written with the digits of Europe in some regions.
        let own_digits = !get("latin digits in").is_some_and(|all| all.split(' ').any(|r| r == region));
        let zero = get("digits").filter(|_| own_digits).and_then(|d| d.chars().next()).unwrap_or('0');
        let mut signs: Vec<_> = signs.chars().map(|c| if c == '_' { '\u{a0}' } else { c }).collect();
        if let Some(own) = get("separators").filter(|_| zero != '0') {
            signs.splice(..2, own.chars());
        }
        let percent = get("percent").unwrap_or("{}%");
        let numbers = Numbers {
            decimal: signs[0],
            group: if signs[1] == '\'' { '’' } else { signs[1] },
            least: if signs.contains(&'2') { 5 } else { 4 },
            pairs: signs.contains(&'i'),
            minus: get("minus").unwrap_or("-"),
            percent: if zero == '0' { percent.into() } else { percent.replace('%', "٪") },
            zero,
        };
        let words = match text {
            "" => Vec::new(),
            _ => BUILT_IN_WORDS.iter().map(|w| get(w).unwrap_or(w)).collect(),
        };
        let dates = dates(text, region, numeric, clock, week, zero);
        // Arabic goes on from right to left after each number.
        let numeric = if t.language == "ar" { dates.numeric.replace('/', "\u{200f}/") } else { dates.numeric };
        let dates = Rc::new(DateLocale { numeric, ..dates });
        Locale { language: tag.into(), fonts: tag.into(), region: region.into(), dates, numbers, words }
    }

    /// The locale of the app, which follows its [`Settings`]. This is for places without a
    /// [`ViewCx`](crate::ViewCx), such as callbacks.
    pub fn shared() -> Rc<Locale> {
        SHARED.with_borrow(Rc::clone)
    }
    pub(crate) fn share(l: &Rc<Locale>) {
        SHARED.set(l.clone());
    }
    /// The locale for what the app and the user have chosen.
    pub(crate) fn choose(app: &Settings, system: &SystemSettings) -> Self {
        let own = app.languages.iter().map(String::as_str);
        let language = match &app.language {
            Some(l) => best(own.clone(), [l.as_str()].into_iter()).unwrap_or(l),
            None => {
                let wanted = system.languages.iter().map(String::as_str);
                best(own.clone(), wanted).or(own.clone().next()).unwrap_or("en")
            }
        };
        let region = |t: &str| if t.contains('-') { Tag::parse(t).region } else { Some(t.to_uppercase()) };
        let user = Some(&system.region).filter(|r| !r.is_empty());
        let region = match (&app.region, user) {
            (Some(r), _) => region(r),
            (None, Some(r)) => region(r),
            (None, None) => Tag::parse(app.language.as_deref().unwrap_or(language)).region,
        };
        let mut l = Self::with_region(language, region.as_deref());
        l.fonts = fonts(language, system);
        if app.region.is_none() {
            let d = Rc::make_mut(&mut l.dates);
            d.hour12 = system.hour12.unwrap_or(d.hour12);
            d.week_start = system.week_start.unwrap_or(d.week_start);
        }
        l
    }

    /// The language as the app calls it in [`App::languages`](crate::App::languages), for
    /// choosing its own words. `en` if it did not name any.
    pub fn language(&self) -> &str {
        &self.language
    }
    /// The country whose customs count, such as `CH`. `001` stands for the whole world.
    pub fn region(&self) -> &str {
        &self.region
    }
    /// Which way the language is written.
    pub fn direction(&self) -> LayoutDirection {
        Tag::parse(&self.language).direction()
    }
    /// Names and conventions for dates and times.
    pub fn dates(&self) -> &Rc<DateLocale> {
        &self.dates
    }
    /// A number with this many decimals and with separators between thousands.
    ///
    /// ```
    /// # use liquid_rust::Locale;
    /// assert_eq!(Locale::new("en").number(1234567.0, 0), "1,234,567");
    /// assert_eq!(Locale::new("en-IN").number(1234567.0, 0), "12,34,567");
    /// assert_eq!(Locale::new("fa").number(-0.5, 1), "\u{200e}−۰٫۵");
    /// ```
    pub fn number(&self, v: f64, decimals: usize) -> String {
        self.write(&format!("{v:.decimals$}"), true)
    }
    /// A share as a percentage without decimals: `0.25` is `25%`.
    pub fn percent(&self, share: f64) -> String {
        self.numbers.percent.replace("{}", &self.number(share * 100.0, 0))
    }
    /// Reads a number the way people write it here, with or without separators, in any
    /// digits. A single separator counts as the decimal sign unless it stands between
    /// thousands: `1.234` is more than a thousand in Germany, and `1.5` is one and a half.
    pub fn parse_number(&self, text: &str) -> Option<f64> {
        let n = &self.numbers;
        let is_space = |c: char| c.is_whitespace() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{61c}');
        let text: String = ascii_digits(text).chars().filter(|c| !is_space(*c)).collect();
        let (sign, digits) = match text.strip_prefix(['-', '−']) {
            Some(rest) => (-1.0, rest),
            None => (1.0, text.as_str()),
        };
        let (whole, fraction) = digits.split_once(n.decimal).unwrap_or((digits, ""));
        // Keyboards have a plain apostrophe.
        let groups: Vec<_> = whole.split(|c| c == n.group || c == '\'' && n.group == '’').collect();
        let (first, last) = (groups[0], groups[groups.len() - 1]);
        let is_whole = |g: &&str| g.len() == 3 || n.pairs && g.len() == 2;
        let grouped = groups.len() > 1 && !first.is_empty() && last.len() == 3 && groups[1..].iter().all(is_whole);
        let plain = match digits.contains(n.decimal) {
            _ if grouped => format!("{}.{fraction}", groups.concat()),
            true => format!("{whole}.{fraction}"),
            false => digits.into(),
        };
        // Or else words such as "inf" would be numbers.
        let v = plain.bytes().all(|b| b.is_ascii_digit() || b == b'.').then(|| plain.parse::<f64>().ok())??;
        Some(sign * v)
    }

    /// Like [`Locale::number`], for text that has the right number of decimals already.
    pub(crate) fn write(&self, plain: &str, grouped: bool) -> String {
        let n = &self.numbers;
        let (minus, digits) = match plain.strip_prefix('-') {
            // Rounding can leave nothing but the sign.
            Some(rest) => (rest.contains(|c| ('1'..='9').contains(&c)), rest),
            None => (false, plain),
        };
        if !digits.starts_with(|c: char| c.is_ascii_digit()) {
            return plain.into();
        }
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let mut out = String::from(if minus { n.minus } else { "" });
        for (i, c) in whole.char_indices() {
            let left = whole.len() - i;
            let starts_group = left % 3 == 0 && (!n.pairs || left == 3) || n.pairs && left > 3 && left % 2 == 1;
            if i > 0 && grouped && whole.len() >= n.least && starts_group {
                out.push(n.group);
            }
            out.push(c);
        }
        if !fraction.is_empty() {
            out.push(n.decimal);
            out.push_str(fraction);
        }
        local_digits(&out, n.zero)
    }
    /// The number as short as it can be, without separators between thousands.
    pub(crate) fn plain(&self, v: impl std::fmt::Display) -> String {
        self.write(&v.to_string(), false)
    }
    /// The translation of a built-in word, or `None` in English.
    pub(crate) fn word(&self, word: &str) -> Option<&'static str> {
        self.words.get(BUILT_IN_WORDS.binary_search(&word).ok()?).copied()
    }
}

/// The parts of a language tag that matter here.
#[derive(Clone, Debug, PartialEq)]
struct Tag {
    language: String,
    script: Option<String>,
    region: Option<String>,
}
impl Tag {
    /// Understands `zh-Hant-TW` as well as `de_AT.UTF-8@euro`.
    fn parse(tag: &str) -> Self {
        let mut parts = tag.split(['.', '@']).next().unwrap_or_default().split(['-', '_']);
        let language = parts.next().unwrap_or_default().to_lowercase();
        let language = match language.as_str() {
            "no" | "nn" => "nb",
            "iw" => "he",
            "in" => "id",
            l => l,
        };
        let mut t = Tag { language: language.into(), script: None, region: None };
        for p in parts {
            match p.len() {
                4 if p.bytes().all(|b| b.is_ascii_alphabetic()) && t.script.is_none() => {
                    t.script = Some(p[..1].to_uppercase() + &p[1..].to_lowercase());
                }
                2 if t.region.is_none() => t.region = Some(p.to_uppercase()),
                3 if t.region.is_none() && p.bytes().all(|b| b.is_ascii_digit()) => t.region = Some(p.into()),
                _ => {}
            }
        }
        if t.language == "zh" && t.script.is_none() {
            let traditional = matches!(t.region.as_deref(), Some("TW" | "HK" | "MO"));
            t.script = Some(if traditional { "Hant" } else { "Hans" }.into());
        }
        t
    }
    /// The file with the words of the language, or nothing.
    fn shipped(&self) -> &'static str {
        let all = LANGUAGES.iter().map(|(t, _)| *t);
        let found = best(all, [self].into_iter()).filter(|t| Tag::parse(t).script == self.script);
        LANGUAGES.iter().find(|(t, _)| Some(*t) == found).map_or("", |(_, text)| text)
    }
    fn direction(&self) -> LayoutDirection {
        let rtl = match self.script.as_deref() {
            Some(s) => matches!(s, "Arab" | "Hebr" | "Thaa" | "Nkoo" | "Syrc" | "Adlm" | "Rohg"),
            None => {
                matches!(
                    &*self.language,
                    "ar" | "he" | "fa" | "ur" | "ps" | "sd" | "ug" | "ckb" | "dv" | "yi" | "nqo" | "syr" | "ks" | "arc"
                )
            }
        };
        if rtl { LayoutDirection::RightToLeft } else { LayoutDirection::LeftToRight }
    }
    /// How well what is written in `self` serves people who want `other`, if at all.
    fn suits(&self, other: &Tag) -> Option<u8> {
        if self.language != other.language {
            return None;
        }
        // Angola writes like Portugal and not like Brazil, and Australia like Britain.
        let is_main = |t: &Tag| match (&*t.language, t.region.as_deref()) {
            ("en" | "es" | "pt", Some(r)) => matches!(r, "US" | "CA" | "PH" | "ES" | "BR"),
            _ => true,
        };
        Some(match () {
            _ if self.script != other.script => 0,
            _ if self.region == other.region => 3,
            _ if is_main(self) == is_main(other) => 2,
            _ => 1,
        })
    }
}
impl From<&str> for Tag {
    fn from(t: &str) -> Self {
        Tag::parse(t)
    }
}
impl From<&Tag> for Tag {
    fn from(t: &Tag) -> Self {
        t.clone()
    }
}

/// The language that fonts are chosen by. Chinese, Japanese and Korean share characters that
/// look different in each of them, so in an app in another language, the first of these that
/// the user reads counts.
fn fonts(app: &str, system: &SystemSettings) -> String {
    let own = Tag::parse(app);
    let others = system.languages.iter().map(|l| Tag::parse(l));
    let shares = |t: &Tag| matches!(&*t.language, "zh" | "ja" | "ko");
    let t = std::iter::once(own.clone()).chain(others).find(shares).unwrap_or(own);
    [Some(t.language), t.script, t.region].into_iter().flatten().collect::<Vec<_>>().join("-")
}

/// The region in the name of a locale, such as `en_DE.UTF-8` or macOS's `en_US@rg=dezzzz`, or
/// an empty text.
pub(crate) fn region_of(locale: &str) -> String {
    match locale.split_once("rg=") {
        Some((_, r)) => r.chars().take(2).collect::<String>().to_uppercase(),
        None => Tag::parse(locale).region.unwrap_or_default(),
    }
}

/// The best of the languages `there` for somebody who reads `wanted`, dearest first.
fn best<'a>(there: impl Iterator<Item = &'a str> + Clone, wanted: impl Iterator<Item: Into<Tag>>) -> Option<&'a str> {
    wanted.map(Into::into).find_map(|w: Tag| {
        let rated = there.clone().filter_map(|t| Some((Tag::parse(t).suits(&w)?, t)));
        // The first of several that are as good.
        rated.reduce(|a, b| if b.0 > a.0 { b } else { a }).map(|r| r.1)
    })
}

/// The value of `key` in a language file.
fn line(text: &'static str, key: &str) -> Option<&'static str> {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(" = "))
}
/// The rest of the line for a region.
fn customs(language: &str, region: &str) -> &'static str {
    let find = |name: &str| REGIONS.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' '));
    find(&format!("{language}-{region}")).or_else(|| find(region)).or_else(|| find(ANYWHERE)).unwrap_or_default()
}

fn dates(text: &'static str, region: &str, numeric: &str, clock: &str, week: &str, zero: char) -> DateLocale {
    let get = |key: &str| line(text, key).map(str::to_owned);
    let numeric = numeric.replace('_', " ");
    let order = match numeric.chars().next() {
        Some('M') => DateOrder::MonthDayYear,
        Some('d') => DateOrder::DayMonthYear,
        _ => DateOrder::YearMonthDay,
    };
    let english = DateLocale::default();
    let d = DateLocale {
        week_start: match week {
            "sat" => Weekday::Saturday,
            "sun" => Weekday::Sunday,
            _ => Weekday::Monday,
        },
        order,
        hour12: clock.starts_with('h'),
        numeric,
        twenty_four_hours: if clock.starts_with('h') { "HH:mm".into() } else { clock.into() },
        zero,
        ..english
    };
    if text.is_empty() {
        // English puts the month first in America and the day anywhere else.
        let american = order == DateOrder::MonthDayYear || region == "CA";
        let (long, short) = if american { ("EEEE, MMMM d, y", "MMM d, y") } else { ("EEEE, d MMMM y", "d MMM y") };
        return DateLocale { long: long.into(), short: short.into(), ..d };
    }
    fn names<const N: usize>(list: Option<String>) -> [String; N] {
        let list = list.unwrap_or_default();
        let mut all = list.split(", ").map(str::to_owned);
        std::array::from_fn(|_| all.next().unwrap_or_default())
    }
    let word = |key: &str| get(key).unwrap_or_default();
    DateLocale {
        months: names(get("months")),
        months_after_day: names(get("months after day")),
        short_months: names(get("short months")),
        weekdays: names(get("weekdays")),
        short_weekdays: names(get("short weekdays")),
        long: word("long"),
        short: word("short"),
        month_and_year: word("month and year"),
        twelve_hours: word("twelve hours"),
        am: word("am"),
        pm: word("pm"),
        day: word("day"),
        month: word("month"),
        year: word("year"),
        hour: word("hour"),
        minute: word("minute"),
        second: word("second"),
        period: word("period"),
        previous: word("previous"),
        next: word("next"),
        ..d
    }
}

/// The digit zero in scripts whose users have it on their keyboards.
const ZEROS: [char; 14] = ['0', '٠', '۰', '०', '০', '੦', '૦', '௦', '౦', '೦', '൦', '๐', '໐', '０'];

/// What a digit of any script is worth.
pub(crate) fn digit(c: char) -> Option<u32> {
    ZEROS.iter().find_map(|z| (c as u32).checked_sub(*z as u32).filter(|d| *d < 10))
}
/// The same text with the digits 0 to 9.
pub(crate) fn ascii_digits(text: &str) -> String {
    text.chars().map(|c| digit(c).and_then(|d| char::from_digit(d, 10)).unwrap_or(c)).collect()
}
/// The same text with the digits of another script.
pub(crate) fn local_digits(text: &str, zero: char) -> String {
    if zero == '0' {
        return text.into();
    }
    let local = |c: char| c.to_digit(10).and_then(|d| char::from_u32(zero as u32 + d)).unwrap_or(c);
    text.chars().map(local).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Date, Time};

    fn system(languages: &[&str], region: &str) -> SystemSettings {
        let languages = languages.iter().map(|l| l.to_string()).collect();
        SystemSettings { languages, region: region.into(), ..Default::default() }
    }
    fn speaks(languages: &[&str]) -> Settings {
        Settings { languages: languages.iter().map(|l| l.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn every_language_is_complete() {
        let names = [
            ("months", 12),
            ("short months", 12),
            ("weekdays", 7),
            ("short weekdays", 7),
            ("region", 1),
            ("month and year", 1),
            ("am", 1),
            ("pm", 1),
            ("day", 1),
            ("month", 1),
            ("year", 1),
            ("hour", 1),
            ("minute", 1),
            ("second", 1),
            ("period", 1),
            ("previous", 1),
            ("next", 1),
        ];
        let optional = ["months after day", "digits", "latin digits in", "separators", "minus", "long", "short"];
        for (tag, text) in LANGUAGES {
            let mut seen = Vec::new();
            for l in text.lines().filter(|l| !l.is_empty()) {
                let (key, value) = l.split_once(" = ").unwrap_or_else(|| panic!("{tag}: {l}"));
                assert!(!value.trim().is_empty() && value == value.trim(), "{tag}: {key}");
                assert!(!seen.contains(&key), "{tag} has {key:?} twice");
                let known = names.iter().any(|n| n.0 == key) || optional.contains(&key);
                let known = known || matches!(key, "percent" | "twelve hours") || BUILT_IN_WORDS.contains(&key);
                assert!(known, "{tag}: nothing asks for {key:?}");
                seen.push(key);
            }
            for word in BUILT_IN_WORDS {
                let own = line(text, word).unwrap_or_else(|| panic!("{word:?} is missing in {tag}"));
                for hole in ["{score}", "{most}", "{first}", "{last}"] {
                    assert_eq!(own.contains(hole), word.contains(hole), "{tag}: {own}");
                }
            }
            for (key, n) in names {
                let list = line(text, key).unwrap_or_else(|| panic!("{key:?} is missing in {tag}"));
                assert_eq!(
                    list.split(", ").count(),
                    if key == "month and year" { list.split(", ").count() } else { n }
                );
            }
            assert!(line(text, "months after day").is_none_or(|l| l.split(", ").count() == 12), "{tag}");
            assert!(line(text, "percent").is_some_and(|p| p.contains("{}")), "{tag}");
            for (key, needs) in [("long", "EMdy"), ("short", "Mdy"), ("month and year", "My"), ("twelve hours", "hma")]
            {
                let pattern = line(text, key).unwrap_or_default();
                assert!(needs.chars().all(|c| pattern.contains(c)), "{tag}: {key} is {pattern:?}");
            }
        }
        assert!(LANGUAGES.is_sorted());
    }

    #[test]
    fn every_region_is_complete() {
        for l in REGIONS.lines() {
            let all: Vec<_> = l.split(' ').collect();
            let [name, date, signs, clock, week] = all[..] else { panic!("{l}") };
            assert!(name.len() == 2 || name == ANYWHERE || name.len() == 5, "{l}");
            assert!("dMy".chars().all(|c| date.contains(c)), "{l}");
            assert!(signs.chars().take(2).all(|c| ".,_'".contains(c)) && signs.len() >= 2, "{l}");
            assert!(matches!(clock, "h:mm" | "H:mm" | "HH:mm" | "HH.mm" | "H.mm"), "{l}");
            assert!(matches!(week, "mon" | "sat" | "sun"), "{l}");
        }
        // Each language has a home there.
        for (tag, text) in LANGUAGES {
            let home = line(text, "region").unwrap_or_default();
            assert!(REGIONS.lines().any(|l| l.starts_with(home)), "{tag}");
        }
    }

    #[test]
    fn the_language_is_the_one_that_the_user_reads_best() {
        let choose = |app: &[&str], wanted: &[&str]| Locale::choose(&speaks(app), &system(wanted, "")).language;
        // An app that does not name its languages is in English.
        assert_eq!(choose(&[], &["de-DE"]), "en");
        assert_eq!(choose(&["en", "de"], &["de-AT", "en-US"]), "de");
        assert_eq!(choose(&["en", "de"], &["pl-PL", "de_DE.UTF-8"]), "de");
        // Nothing fits.
        assert_eq!(choose(&["fr", "de"], &["pl"]), "fr");
        // The nearest of several kinds.
        assert_eq!(choose(&["en", "pt", "pt-PT"], &["pt-PT"]), "pt-PT");
        assert_eq!(choose(&["en", "pt-BR", "pt-PT"], &["pt-AO"]), "pt-PT");
        assert_eq!(choose(&["en-US", "en-GB"], &["en-AU"]), "en-GB");
        assert_eq!(choose(&["en-US", "en-GB"], &["en"]), "en-US");
        assert_eq!(choose(&["zh-Hans", "zh-Hant"], &["zh-TW"]), "zh-Hant");
        assert_eq!(choose(&["zh-CN", "zh-HK"], &["zh-Hant-TW"]), "zh-HK");
        assert_eq!(choose(&["en", "nb"], &["nn-NO"]), "nb");
        // The user's own choice in the app.
        let app = Settings { language: Some("fr".into()), ..speaks(&["en", "fr", "de"]) };
        assert_eq!(Locale::choose(&app, &system(&["de"], "DE")).language(), "fr");
    }

    #[test]
    fn the_region_is_that_of_the_user_in_any_language() {
        let day = Date::new(2026, 1, 31).unwrap();
        let l = Locale::choose(&speaks(&[]), &system(&["de-DE"], "DE"));
        assert_eq!((l.language(), l.region()), ("en", "DE"));
        assert_eq!(l.dates().format_long(day), "Saturday, 31 January 2026");
        assert_eq!(l.dates().format_numeric(day), "31.1.2026");
        assert_eq!(l.dates().format_time(Time::hm(17, 5)), "17:05");
        assert_eq!(l.number(1234.5, 1), "1.234,5");
        assert_eq!(l.dates().week_start, Weekday::Monday);
        assert_eq!(l.word("Copy"), None);
        // Changes that the user has made to them.
        let s = SystemSettings { hour12: Some(true), week_start: Some(Weekday::Saturday), ..system(&["de"], "DE") };
        let l = Locale::choose(&speaks(&["de"]), &s);
        assert_eq!(l.dates().format_time(Time::hm(17, 5)), "5:05 PM");
        assert_eq!(l.dates().week_start, Weekday::Saturday);
        // The app may choose the region as well.
        let l = Locale::choose(&Settings { region: Some("us".into()), ..speaks(&["de"]) }, &s);
        assert_eq!((l.region(), l.dates().week_start), ("US", Weekday::Sunday));
        // Nothing is known about it.
        let l = Locale::choose(&speaks(&["ca"]), &system(&["ca-XX"], "XX"));
        assert_eq!(l.dates().format_numeric(day), "31/01/2026");
    }

    #[test]
    fn dates_and_times_are_written_as_in_their_country() {
        let day = Date::new(2026, 1, 31).unwrap();
        for (tag, long, short, numeric, month, time) in [
            ("en", "Saturday, January 31, 2026", "Jan 31, 2026", "1/31/2026", "January 2026", "5:05 PM"),
            ("en-GB", "Saturday, 31 January 2026", "31 Jan 2026", "31/01/2026", "January 2026", "17:05"),
            ("es", "sábado, 31 de enero de 2026", "31 ene 2026", "31/1/2026", "enero de 2026", "17:05"),
            ("fi", "lauantai 31. tammikuuta 2026", "31.1.2026", "31.1.2026", "tammikuu 2026", "17.05"),
            (
                "ru",
                "суббота, 31 января 2026\u{a0}г.",
                "31 янв. 2026\u{a0}г.",
                "31.01.2026",
                "январь 2026\u{a0}г.",
                "17:05",
            ),
            ("hu", "2026. január 31., szombat", "2026. jan. 31.", "2026. 01. 31.", "2026. január", "17:05"),
            ("ja", "2026年1月31日土曜日", "2026年1月31日", "2026/1/31", "2026年1月", "17:05"),
            ("ko", "2026년 1월 31일 토요일", "2026년 1월 31일", "2026. 1. 31.", "2026년 1월", "오후 5:05"),
            ("he", "יום שבת, 31 בינואר 2026", "31 בינו׳ 2026", "31.1.2026", "ינואר 2026", "17:05"),
            ("ar-EG", "السبت، ٣١ يناير ٢٠٢٦", "٣١ يناير ٢٠٢٦", "٣١\u{200f}/١\u{200f}/٢٠٢٦", "يناير ٢٠٢٦", "٥:٠٥ م"),
            ("ar-MA", "السبت، 31 يناير 2026", "31 يناير 2026", "31\u{200f}/1\u{200f}/2026", "يناير 2026", "17:05"),
            ("fa", "شنبه ۳۱ ژانویه ۲۰۲۶", "۳۱ ژانویه ۲۰۲۶", "۲۰۲۶/۱/۳۱", "ژانویه ۲۰۲۶", "۱۷:۰۵"),
        ] {
            let l = Locale::new(tag);
            let d = l.dates();
            let is = (d.format_long(day), d.format_short(day), d.format_numeric(day), d.format_month(day));
            assert_eq!(is, (long.into(), short.into(), numeric.into(), month.into()), "{tag}");
            assert_eq!(d.format_time(Time::hm(17, 5)), time, "{tag}");
        }
        assert_eq!(Locale::new("da").dates().format_time(Time::new(9, 5, 7).unwrap()), "09.05.07");
    }

    #[test]
    fn what_is_written_can_be_read_again() {
        for (tag, _) in LANGUAGES.iter().chain(&[("en", ""), ("en-GB", ""), ("ar-MA", ""), ("fr-CA", "")]) {
            let l = Locale::new(tag);
            let d = l.dates();
            for month in 1..=12 {
                let day = Date::new(2026, month, 28).unwrap();
                for text in [d.format_short(day), d.format_long(day), d.format_numeric(day), day.to_string()] {
                    assert_eq!(d.parse_date(&text), Some(day), "{tag}: {text}");
                }
            }
            for (t, twelve) in [(Time::hm(0, 7), true), (Time::hm(12, 30), true), (Time::new(17, 5, 9).unwrap(), false)]
            {
                for hour12 in [twelve, false] {
                    let text = DateLocale { hour12, ..(**d).clone() }.format_time(t);
                    assert_eq!(d.parse_time(&text), Some(t), "{tag}: {text}");
                }
            }
            for v in [0.0, -0.5, 7.25, 1234.5, -1234567.75] {
                let text = l.number(v, 2);
                assert_eq!(l.parse_number(&text), Some(v), "{tag}: {text}");
            }
        }
    }

    #[test]
    fn numbers_are_written_as_in_their_country() {
        for (tag, small, large, half) in [
            ("en", "1,234.5", "1,234,567", "50%"),
            ("en-IN", "1,234.5", "12,34,567", "50%"),
            ("de", "1.234,5", "1.234.567", "50\u{a0}%"),
            ("de-CH", "1’234.5", "1’234’567", "50\u{a0}%"),
            ("es", "1234,5", "1.234.567", "50\u{a0}%"),
            ("es-MX", "1,234.5", "1,234,567", "50\u{a0}%"),
            ("pl", "1234,5", "1\u{a0}234\u{a0}567", "50%"),
            ("tr", "1.234,5", "1.234.567", "%50"),
            ("fa", "۱٬۲۳۴٫۵", "۱٬۲۳۴٬۵۶۷", "۵۰٪"),
        ] {
            let l = Locale::new(tag);
            assert_eq!((l.number(1234.5, 1), l.number(1234567.0, 0)), (small.into(), large.into()), "{tag}");
            assert_eq!(l.percent(0.5), half, "{tag}");
        }
        let en = Locale::default();
        assert_eq!(
            (en.number(-0.04, 1), en.number(-0.06, 1), en.number(f64::NAN, 0)),
            ("0.0".into(), "-0.1".into(), "NaN".into())
        );
        assert_eq!(Locale::new("sv").number(-2.0, 0), "−2");
        assert_eq!(en.plain(2026), "2026");
    }

    #[test]
    fn numbers_are_read_in_any_digits() {
        let read = |tag: &str, text: &str| Locale::new(tag).parse_number(text);
        assert_eq!(read("de", "1,5"), Some(1.5));
        assert_eq!(read("de", "1.5"), Some(1.5));
        assert_eq!(read("de", "1.234"), Some(1234.0));
        assert_eq!(read("en", "1.234"), Some(1.234));
        assert_eq!(read("en", "٣٫٥"), None);
        assert_eq!(read("ar-EG", "٣٫٥"), Some(3.5));
        assert_eq!(read("ar-EG", "3.5"), Some(3.5));
        assert_eq!(read("de-CH", "12'500"), Some(12500.0));
        assert_eq!(read("fr", " 12 500,25 "), Some(12500.25));
        assert_eq!(read("en-IN", "12,34,567"), Some(1234567.0));
        for bad in ["", "-", ".", "a", "inf", "NaN", "1e5", "1,2,3", "1.2.3", "٪"] {
            assert_eq!(read("en", bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_direction_follows_the_script() {
        for (tag, rtl) in [("ar", true), ("he-IL", true), ("iw", true), ("fa", true), ("ur-PK", true), ("de", false)] {
            assert_eq!(Locale::new(tag).direction().is_rtl(), rtl, "{tag}");
        }
        assert!(Locale::new("pa-Arab").direction().is_rtl() && !Locale::new("ku-Latn").direction().is_rtl());
        assert_eq!((region_of("en_US@rg=dezzzz"), region_of("pt_BR.UTF-8")), ("DE".into(), "BR".into()));
    }

    #[test]
    fn chinese_characters_look_as_the_user_knows_them() {
        let fonts = |tag: &str, user: &[&str]| fonts(tag, &system(user, ""));
        assert_eq!(fonts("ja", &["zh-Hans"]), "ja");
        assert_eq!(fonts("en", &["en-US", "ko_KR.UTF-8", "ja"]), "ko-KR");
        assert_eq!(fonts("en", &["zh_TW"]), "zh-Hant-TW");
        assert_eq!(fonts("de", &["en-US"]), "de");
    }
}
