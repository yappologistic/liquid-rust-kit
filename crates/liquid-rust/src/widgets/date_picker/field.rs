//! Fields for typing dates and times part by part, as native date fields do.

use std::rc::Rc;

use super::super::badge::also;
use super::super::button::paint_quiet;
use super::super::menu::on_new_surface;
use super::super::modifiers::EnvMod;
use super::super::text_field::FieldButton;
use super::locale::{Pattern, Piece, pieces};
use super::{Date, DateLocale, DateTime, Time, calendar, days_in_month};
use crate::fold::fold;
use crate::locale::digit;
use crate::words::tr;
use crate::{
    AccessCx, AnchorAlign, Animated, Binding, BuildCx, Color, Constraints, Cx, Decor, Edge, El, Emphasis, Env, Event,
    EventCx, GlassKind, Icon, Key, KeyEvent, LayoutCx, NamedKey, OnChange, Overlay, PaintCx, Placement, Point,
    PointerButton, Rect, Size, Spring, TextOptions, TextStyle, View, Widget, icons, pt, rect, size, time_wheel,
    view::wrap,
};

/// What a [`date_picker`] or [`time_picker`] can edit: a [`Date`] or [`Time`], or an
/// `Option` of one, which may be empty.
pub trait PickerValue<T>: Copy + 'static {
    /// Whether there may be no value.
    const OPTIONAL: bool;
    /// The value, if there is one.
    fn get(self) -> Option<T>;
    /// The other way round. `None` if something is needed but missing.
    fn from_option(v: Option<T>) -> Option<Self>;
}
macro_rules! picker_values {
    ($($t:ty)*) => {$(
        impl PickerValue<$t> for $t {
            const OPTIONAL: bool = false;
            fn get(self) -> Option<$t> {
                Some(self)
            }
            fn from_option(v: Option<$t>) -> Option<Self> {
                v
            }
        }
        impl PickerValue<$t> for Option<$t> {
            const OPTIONAL: bool = true;
            fn get(self) -> Option<$t> {
                self
            }
            fn from_option(v: Option<$t>) -> Option<Self> {
                Some(v)
            }
        }
    )*};
}
picker_values!(Date Time);

/// A [`PickerValue`] or a [`Binding`] to one, as accepted by [`date_picker`] and
/// [`time_picker`].
pub trait PickerSource<S: 'static, T> {
    /// What is being picked.
    type Value: PickerValue<T>;
    /// The value and how to change it.
    fn binding(self) -> Binding<S, Self::Value>;
}
impl<S: 'static, T, V: PickerValue<T>> PickerSource<S, T> for Binding<S, V> {
    type Value = V;
    fn binding(self) -> Self {
        self
    }
}
impl<S: 'static, T, V: PickerValue<T>> PickerSource<S, T> for V {
    type Value = V;
    fn binding(self) -> Binding<S, V> {
        self.into()
    }
}
/// Lets what may be empty change an app's value, which may have to be there.
fn optional<S: 'static, T: 'static, V: PickerValue<T>>(set: Option<OnChange<S, V>>) -> Option<OnChange<S, Option<T>>> {
    let set = set?;
    Some(Rc::new(move |s, v, cx| {
        if let Some(v) = V::from_option(v) {
            set(s, v, cx)
        }
    }))
}

/// Edits a [`Date`] in a compact field. Create one with [`date_picker`].
#[must_use]
pub struct DatePicker<S: 'static, V = Date> {
    value: Binding<S, V>,
    locale: Rc<DateLocale>,
    min: Date,
    max: Date,
    today: Option<Date>,
    numeric: bool,
    label: String,
    placeholder: Option<String>,
}
/// A field whose parts can be typed or stepped with the arrow keys. Its button opens
/// a [`calendar`], as do Space and Enter.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { due: Date }
/// # fn view(app: &App) -> impl View<App> {
/// date_picker(bind!(app.due)).label("Due date").min(Date::today())
/// # }
/// ```
///
/// With an `Option<Date>` it may be empty. Then it shows a
/// [`placeholder`](DatePicker::placeholder), and otherwise a button that clears it, as do
/// Backspace and Delete.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { reminder: Option<Date> }
/// # fn view(app: &App) -> impl View<App> {
/// date_picker(bind!(app.reminder)).label("Reminder").placeholder("Never")
/// # }
/// ```
pub fn date_picker<S: 'static, B: PickerSource<S, Date>>(value: B) -> DatePicker<S, B::Value> {
    DatePicker {
        value: value.binding(),
        locale: DateLocale::shared(),
        min: Date::MIN,
        max: Date::MAX,
        today: None,
        numeric: false,
        label: String::new(),
        placeholder: None,
    }
}
impl<S: 'static, V: PickerValue<Date>> DatePicker<S, V> {
    /// Runs when the user changes the date.
    pub fn on_change(mut self, f: impl Fn(&mut S, V, &mut Cx) + 'static) -> Self {
        also(&mut self.value, f);
        self
    }
    /// What screen readers call the field.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// What an empty field shows. The default is `"No date"`.
    pub fn placeholder(mut self, t: impl Into<String>) -> Self {
        self.placeholder = Some(t.into());
        self
    }
    /// Names and conventions; the default comes from [`DateLocale::set_default`].
    pub fn locale(mut self, l: impl Into<Rc<DateLocale>>) -> Self {
        self.locale = l.into();
        self
    }
    /// The first day that can be picked.
    pub fn min(mut self, d: Date) -> Self {
        self.min = d;
        self
    }
    /// The last day that can be picked.
    pub fn max(mut self, d: Date) -> Self {
        self.max = d;
        self
    }
    /// Overrides which day the calendar marks as today.
    pub fn today(mut self, d: Date) -> Self {
        self.today = Some(d);
        self
    }
    /// Shows the month as a number instead of a name.
    pub fn numeric(mut self) -> Self {
        self.numeric = true;
        self
    }
}
impl<S: 'static, V: PickerValue<Date>> View<S> for DatePicker<S, V> {
    fn el(self) -> El<S> {
        let DatePicker { value: Binding { value, set }, locale, min, max, today, numeric, label, placeholder } = self;
        let (value, set) = (value.get(), optional(set));
        let popover = {
            let (set, locale) = (set.clone(), locale.clone());
            move || {
                let mut c = calendar(Binding { value, set }).locale(locale).min(min).max(max).closes_overlay();
                if let Some(t) = today {
                    c = c.today(t);
                }
                c.padding((14.0, 10.0, 12.0, 10.0))
            }
        };
        let set = set.map(|f| -> OnChange<S, Option<DateTime>> {
            Rc::new(move |s, v: Option<DateTime>, cx| f(s, v.map(|v| v.date), cx))
        });
        El::new(Field {
            kind: Kind::Date { numeric },
            value: value.or(today).unwrap_or_else(Date::today).at(Time::MIDNIGHT),
            empty: value.is_none(),
            optional: V::OPTIONAL,
            placeholder: placeholder.unwrap_or_else(|| tr("No date")),
            set,
            limits: (min.at(Time::MIDNIGHT), max.at(Time::MIDNIGHT)),
            locale,
            label,
            popover: Some(Box::new(popover)),
        })
    }
}

/// Edits a [`Time`] in a compact field. Create one with [`time_picker`].
#[must_use]
pub struct TimePicker<S: 'static, V = Time> {
    value: Binding<S, V>,
    locale: Rc<DateLocale>,
    hour12: Option<bool>,
    seconds: bool,
    step: u8,
    min: Time,
    max: Time,
    label: String,
    placeholder: Option<String>,
}
/// A field whose parts can be typed or stepped with the arrow keys. Its button opens
/// a [`time_wheel`], as do Space and Enter.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { alarm: Time }
/// # fn view(app: &App) -> impl View<App> {
/// time_picker(bind!(app.alarm)).label("Alarm").minute_step(5)
/// # }
/// ```
///
/// With an `Option<Time>` it may be empty, like a [`date_picker`]. Opening an empty one
/// begins with the current time.
pub fn time_picker<S: 'static, B: PickerSource<S, Time>>(value: B) -> TimePicker<S, B::Value> {
    TimePicker {
        value: value.binding(),
        locale: DateLocale::shared(),
        hour12: None,
        seconds: false,
        step: 1,
        min: Time::MIDNIGHT,
        max: Time::MAX,
        label: String::new(),
        placeholder: None,
    }
}
impl<S: 'static, V: PickerValue<Time>> TimePicker<S, V> {
    /// Runs when the user changes the time.
    pub fn on_change(mut self, f: impl Fn(&mut S, V, &mut Cx) + 'static) -> Self {
        also(&mut self.value, f);
        self
    }
    /// What screen readers call the field.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    /// What an empty field shows. The default is `"No time"`.
    pub fn placeholder(mut self, t: impl Into<String>) -> Self {
        self.placeholder = Some(t.into());
        self
    }
    /// Names and the default for the twelve-hour clock.
    pub fn locale(mut self, l: impl Into<Rc<DateLocale>>) -> Self {
        self.locale = l.into();
        self
    }
    /// Overrides whether the clock has twelve hours.
    pub fn hour12(mut self, on: bool) -> Self {
        self.hour12 = Some(on);
        self
    }
    /// Shows seconds as well.
    pub fn seconds(mut self) -> Self {
        self.seconds = true;
        self
    }
    /// How far the arrow keys and the drums move the minutes. Any minute can be typed.
    pub fn minute_step(mut self, n: u8) -> Self {
        self.step = n.clamp(1, 30);
        self
    }
    /// The earliest time that can be entered.
    pub fn min(mut self, t: Time) -> Self {
        self.min = t;
        self
    }
    /// The latest time that can be entered.
    pub fn max(mut self, t: Time) -> Self {
        self.max = t;
        self
    }
}
impl<S: 'static, V: PickerValue<Time>> View<S> for TimePicker<S, V> {
    fn el(self) -> El<S> {
        let TimePicker { value, locale, hour12, seconds, step, min, max, label, placeholder } = self;
        let (now, set) = (value.value.get(), optional(value.set));
        let hour12 = hour12.unwrap_or(locale.hour12);
        let day = Date::default();
        let value = now.unwrap_or_else(|| {
            let t = DateTime::now().time;
            Time::hm(t.hour(), t.minute() / step * step)
        });
        let popover = {
            let (set, locale) = (set.clone(), locale.clone());
            move || {
                let set = set.map(|f| -> OnChange<S, Time> {
                    Rc::new(move |s, t: Time, cx| f(s, Some(t.min(max).max(min)), cx))
                });
                let mut w = time_wheel(Binding { value, set }).locale(locale).hour12(hour12).minute_step(step);
                if seconds {
                    w = w.seconds();
                }
                w.padding(10.0)
            }
        };
        let set = set.map(|f| -> OnChange<S, Option<DateTime>> {
            Rc::new(move |s, v: Option<DateTime>, cx| f(s, v.map(|v| v.time), cx))
        });
        El::new(Field {
            kind: Kind::Time { hour12, seconds, step },
            value: day.at(value),
            empty: now.is_none(),
            optional: V::OPTIONAL,
            placeholder: placeholder.unwrap_or_else(|| tr("No time")),
            set,
            limits: (day.at(min), day.at(max)),
            locale,
            label,
            popover: Some(Box::new(popover)),
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Date { numeric: bool },
    Time { hour12: bool, seconds: bool, step: u8 },
}

/// One part of a date or time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
    Half,
}

/// A part with the text that follows it.
struct Part {
    unit: Unit,
    after: String,
}
impl Part {
    /// The text without a space at its end, which is not measured.
    fn mark(&self) -> &str {
        self.after.trim_end()
    }
    fn has_gap(&self) -> bool {
        self.after.ends_with(char::is_whitespace)
    }
}

#[derive(Default)]
struct FieldState {
    active: usize,
    /// Digits or letters typed into the active part so far.
    typed: String,
    /// The last key filled a part, so a space that follows separates and does not press.
    went_on: bool,
    open: bool,
    /// The pointer went down on the button, or a finger anywhere.
    pressed: bool,
    hover: Animated<f32>,
    /// The size of the text. It is smaller in a field that is too narrow for it.
    font_size: f32,
    /// How wide the button is. With very little room it gives way to the text.
    button: f32,
    /// Horizontal extent of every part, relative to the field.
    spans: Vec<(f32, f32)>,
}

/// Both pickers edit a [`DateTime`] of which they show one half.
struct Field<S: 'static> {
    kind: Kind,
    /// Where an empty field begins once something is typed.
    value: DateTime,
    empty: bool,
    optional: bool,
    placeholder: String,
    set: Option<OnChange<S, Option<DateTime>>>,
    limits: (DateTime, DateTime),
    locale: Rc<DateLocale>,
    label: String,
    popover: Option<Box<dyn FnOnce() -> El<S>>>,
}

/// How much smaller than usual the text of a narrow field can be.
const SMALLEST: f32 = 0.7;

/// The size at which text that is `w` wide at the size `usual` fits into `room`. Letters of
/// some fonts, such as that of macOS, get relatively wider when they are small, so what comes
/// out is measured with `width` and corrected, which hardly ever takes more than once.
fn fitting(usual: f32, mut w: f32, room: f32, mut width: impl FnMut(f32) -> f32) -> f32 {
    let (mut size, least) = (usual, usual * SMALLEST);
    for _ in 0..6 {
        if w <= room || size <= least {
            break;
        }
        // A hair less, or the last correction would never be enough.
        size = (size * (room - 0.5) / w).max(least);
        w = width(size);
    }
    size
}

impl<S: 'static> Field<S> {
    /// The parts in display order.
    fn parts(&self) -> Vec<Part> {
        let mut parts: Vec<Part> = Vec::new();
        let pattern = match self.kind {
            Kind::Date { numeric } => {
                self.locale.pattern(if numeric { Pattern::Numeric } else { Pattern::Short }).to_owned()
            }
            Kind::Time { hour12, seconds, .. } => self.locale.time_pattern(hour12, seconds),
        };
        for p in pieces(&pattern) {
            let unit = match p {
                Piece::Value('y', _) => Unit::Year,
                Piece::Value('M', _) => Unit::Month,
                Piece::Value('d', _) => Unit::Day,
                Piece::Value('h' | 'H', _) => Unit::Hour,
                Piece::Value('m', _) => Unit::Minute,
                Piece::Value('s', _) => Unit::Second,
                Piece::Value(..) => Unit::Half,
                Piece::Text(t) => {
                    if let Some(last) = parts.last_mut() {
                        last.after = t;
                    }
                    continue;
                }
            };
            parts.push(Part { unit, after: String::new() });
        }
        parts
    }
    fn unit(&self, i: usize) -> Option<Unit> {
        self.parts().get(i).map(|p| p.unit)
    }
    fn hour12(&self) -> bool {
        matches!(self.kind, Kind::Time { hour12: true, .. })
    }
    fn named_months(&self) -> bool {
        self.kind == Kind::Date { numeric: false } && self.locale.pattern(Pattern::Short).contains("MMM")
    }
    fn get(&self, u: Unit) -> i32 {
        let (d, t) = (self.value.date, self.value.time);
        match u {
            Unit::Year => d.year(),
            Unit::Month => d.month() as i32,
            Unit::Day => d.day() as i32,
            Unit::Hour if self.hour12() => t.hour12() as i32,
            Unit::Hour => t.hour() as i32,
            Unit::Minute => t.minute() as i32,
            Unit::Second => t.second() as i32,
            Unit::Half => t.is_pm() as i32,
        }
    }
    fn range(&self, u: Unit) -> (i32, i32) {
        let d = self.value.date;
        match u {
            Unit::Year => (1, 9999),
            Unit::Month => (1, 12),
            Unit::Day => (1, days_in_month(d.year(), d.month()) as i32),
            Unit::Hour if self.hour12() => (1, 12),
            Unit::Hour => (0, 23),
            Unit::Minute | Unit::Second => (0, 59),
            Unit::Half => (0, 1),
        }
    }
    /// The value with one part replaced. `v` must be in the part's range.
    fn with(&self, u: Unit, v: i32) -> DateTime {
        let DateTime { date: d, time: t } = self.value;
        let small = v as u8;
        let time = |h: u8, m: u8, s: u8| d.at(Time::new(h, m, s).unwrap_or(t));
        match u {
            Unit::Year => Date::clamped(v, d.month(), d.day()).at(t),
            Unit::Month => Date::clamped(d.year(), small, d.day()).at(t),
            Unit::Day => Date::clamped(d.year(), d.month(), small).at(t),
            Unit::Hour if self.hour12() => time(small % 12 + 12 * t.is_pm() as u8, t.minute(), t.second()),
            Unit::Hour => time(small, t.minute(), t.second()),
            Unit::Minute => time(t.hour(), small, t.second()),
            Unit::Second => time(t.hour(), t.minute(), small),
            Unit::Half => time(t.hour() % 12 + 12 * small, t.minute(), t.second()),
        }
    }
    fn text(&self, u: Unit, typed: Option<&str>) -> String {
        if let Some(t) = typed.filter(|t| t.starts_with(|c: char| c.is_ascii_digit())) {
            return self.locale.digits(t);
        }
        let v = self.get(u);
        let text = match u {
            Unit::Month if self.named_months() => self.locale.short_months[v as usize - 1].clone(),
            Unit::Half if v == 0 => self.locale.am.clone(),
            Unit::Half => self.locale.pm.clone(),
            Unit::Year => format!("{v:04}"),
            Unit::Day if self.named_months() => v.to_string(),
            Unit::Hour if self.hour12() => v.to_string(),
            _ => format!("{v:02}"),
        };
        self.locale.digits(text)
    }

    fn change(&mut self, cx: &mut EventCx<S>, v: DateTime) {
        let v = v.min(self.limits.1).max(self.limits.0);
        if (v != self.value || self.empty)
            && let Some(set) = &self.set
        {
            // Kept here as well, for keys that arrive before the next rebuild.
            (self.value, self.empty) = (v, false);
            cx.change(set, Some(v));
        }
        cx.request_frame();
    }
    fn clear(&mut self, st: &mut FieldState, cx: &mut EventCx<S>) {
        (st.active, self.empty) = (0, true);
        st.typed.clear();
        if let Some(set) = &self.set {
            cx.change(set, None);
        }
    }
    fn step(&mut self, st: &mut FieldState, cx: &mut EventCx<S>, by: i32) {
        st.typed.clear();
        if self.empty {
            return self.change(cx, self.value);
        }
        let Some(u) = self.unit(st.active) else { return };
        let ((lo, hi), v) = (self.range(u), self.get(u));
        let by = match (u, self.kind) {
            // From 10:07 in steps of five to 10:10, not 10:12.
            (Unit::Minute, Kind::Time { step, .. }) => {
                let s = step as i32;
                let to = if by > 0 { v.div_euclid(s) + 1 } else { (v + s - 1).div_euclid(s) - 1 };
                let last = (hi / s) * s;
                (if to < 0 {
                    last
                } else if to * s > last {
                    0
                } else {
                    to * s
                }) - v
            }
            _ => by,
        };
        let n = self.with(u, lo + (v - lo + by).rem_euclid(hi - lo + 1));
        self.change(cx, n);
    }
    /// Takes a digit or letter. Moves on when the part cannot get any longer.
    fn type_char(&mut self, st: &mut FieldState, cx: &mut EventCx<S>, c: char) {
        let last = self.parts().len().saturating_sub(1);
        let Some(digit) = digit(c) else { return self.type_letter(st, cx, c) };
        let after_name = self.unit(st.active) == Some(Unit::Half) || st.typed.starts_with(char::is_alphabetic);
        if after_name && st.active < last {
            self.activate(st, cx, st.active + 1);
        }
        let Some(u) = self.unit(st.active).filter(|u| *u != Unit::Half) else { return };
        if self.empty {
            self.change(cx, self.value);
        }
        if !st.typed.starts_with(|c: char| c.is_ascii_digit()) {
            st.typed.clear();
        }
        // The full month length counts while typing, as the month may follow the day.
        let (lo, hi) = if u == Unit::Day { (1, 31) } else { self.range(u) };
        st.typed.push_str(&digit.to_string());
        let mut v = st.typed.parse::<i32>().unwrap_or(0);
        if v > hi {
            st.typed = digit.to_string();
            v = digit as i32;
        }
        let full = if u == Unit::Year { st.typed.len() == 4 } else { st.typed.len() == 2 || v * 10 > hi };
        if v >= lo && (u != Unit::Year || full) {
            let v = v.min(self.range(u).1);
            self.change(cx, self.with(u, v));
        }
        if full {
            st.typed.clear();
            st.active = (st.active + 1).min(last);
            st.went_on = true;
        }
        cx.request_frame();
    }
    /// Chooses the first name that begins with the letters typed so far.
    fn type_letter(&mut self, st: &mut FieldState, cx: &mut EventCx<S>, c: char) {
        let Some(u) = self.unit(st.active) else { return };
        let l = self.locale.clone();
        let names: Vec<Vec<&str>> = match u {
            // Many people have no key for their own words, such as 午前.
            Unit::Half => vec![vec![&l.am, "am"], vec![&l.pm, "pm"]],
            Unit::Month if self.named_months() => {
                (0..12).map(|i| vec![&*l.short_months[i], &*l.months[i], &*l.months_after_day[i]]).collect()
            }
            _ => return,
        };
        let find = |t: &str| {
            let starts = |name: &&str| fold(name).starts_with(t);
            names.iter().position(|all| all.iter().any(starts))
        };
        let c = fold(&c.to_string());
        if c.is_empty() {
            return;
        }
        let longer = format!("{}{c}", st.typed);
        let hit = match find(&longer) {
            Some(i) => Some((i, longer)),
            None => find(&c).map(|i| (i, c)),
        };
        if let Some((i, typed)) = hit {
            st.typed = typed;
            self.change(cx, self.with(u, i as i32 + self.range(u).0));
        }
    }
    /// Completes a year typed with two digits, and forgets what was typed.
    fn finish(&mut self, st: &mut FieldState, cx: &mut EventCx<S>) {
        let typed = std::mem::take(&mut st.typed);
        st.went_on = false;
        if self.unit(st.active) == Some(Unit::Year)
            && let Ok(v) = typed.parse::<i32>()
            && v > 0
        {
            let v = if typed.len() <= 2 { 2000 + v } else { v };
            self.change(cx, self.with(Unit::Year, v));
        }
        cx.request_frame();
    }
    fn activate(&mut self, st: &mut FieldState, cx: &mut EventCx<S>, i: usize) {
        self.finish(st, cx);
        st.active = i;
    }
    fn open(&mut self, st: &mut FieldState, cx: &mut EventCx<S>) {
        self.finish(st, cx);
        // Drums always show some time, so that is what is chosen.
        if self.empty && matches!(self.kind, Kind::Time { .. }) {
            self.change(cx, self.value);
        }
        st.open = true;
        cx.request_rebuild();
    }
    fn iso(&self) -> String {
        match self.kind {
            Kind::Date { .. } => self.value.date.to_string(),
            Kind::Time { .. } => self.value.time.to_string(),
        }
    }
    /// Takes a date or time as text, in the way of the language or as `iso` writes it.
    fn set_text(&mut self, st: &mut FieldState, cx: &mut EventCx<S>, t: &str) {
        if t.is_empty() && self.optional {
            return self.clear(st, cx);
        }
        let DateTime { date, time } = self.value;
        let v = match self.kind {
            Kind::Date { .. } => self.locale.parse_date(t).map(|d| d.at(time)),
            Kind::Time { .. } => self.locale.parse_time(t).map(|t| date.at(t)),
        };
        if let Some(v) = v {
            st.typed.clear();
            self.change(cx, v);
        }
    }
    /// Returns whether the key was used.
    fn key(&mut self, st: &mut FieldState, cx: &mut EventCx<S>, k: &KeyEvent) -> bool {
        let last = self.parts().len().saturating_sub(1);
        if k.mods.command() {
            match &k.key {
                Key::Character(c) if c.eq_ignore_ascii_case("c") && !self.empty => {
                    let t = self.iso();
                    cx.cx().set_clipboard(t);
                }
                Key::Character(c) if c.eq_ignore_ascii_case("v") => {
                    if let Some(t) = cx.cx().clipboard().filter(|t| !t.is_empty()) {
                        self.set_text(st, cx, &t);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if k.mods.ctrl || k.mods.meta || (k.mods.alt && !k.is(NamedKey::ArrowDown)) {
            return false;
        }
        let went_on = std::mem::take(&mut st.went_on);
        match &k.key {
            Key::Named(n) => match n {
                NamedKey::ArrowDown if k.mods.alt => self.open(st, cx),
                // A separator, as in 5 Mar.
                NamedKey::Space if went_on => {}
                NamedKey::Space if !st.typed.is_empty() => self.activate(st, cx, (st.active + 1).min(last)),
                NamedKey::Enter | NamedKey::Space | NamedKey::F4 if !k.repeat => self.open(st, cx),
                NamedKey::ArrowUp => self.step(st, cx, 1),
                NamedKey::ArrowDown => self.step(st, cx, -1),
                NamedKey::ArrowLeft => self.activate(st, cx, self.beside(st, false)),
                NamedKey::ArrowRight => self.activate(st, cx, self.beside(st, true)),
                NamedKey::Tab if self.empty => return false,
                NamedKey::Tab if k.mods.shift && st.active > 0 => self.activate(st, cx, st.active - 1),
                NamedKey::Tab if !k.mods.shift && st.active < last => self.activate(st, cx, st.active + 1),
                NamedKey::Backspace | NamedKey::Delete => {
                    if st.typed.pop().is_none() && self.optional && !self.empty {
                        self.clear(st, cx);
                    }
                    cx.request_frame();
                }
                _ => {
                    self.finish(st, cx);
                    return false;
                }
            },
            Key::Character(c) => {
                for c in c.chars() {
                    // Names may have signs inside that are not letters, as in Hindi.
                    if c.is_alphanumeric() || !c.is_ascii() && !c.is_whitespace() {
                        self.type_char(st, cx, c);
                    } else if !st.typed.is_empty() {
                        // A separator ends a part early, as in 3/14.
                        self.activate(st, cx, (st.active + 1).min(last));
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn font(&self, env: &Env) -> TextStyle {
        env.theme.typography.body.clone().size(env.size.font_size()).weight(500.0).tabular()
    }
    fn icon(&self) -> Icon {
        if matches!(self.kind, Kind::Date { .. }) { icons::CALENDAR } else { icons::CLOCK }
    }
    /// The space of the button at the end.
    fn button(&self, st: &FieldState, r: Rect) -> Rect {
        rect(r.right() - st.button, r.y, st.button, r.h)
    }
    /// Index of the part next to the active one on screen, or of the active one at the ends.
    fn beside(&self, st: &FieldState, after: bool) -> usize {
        let n = self.parts().len();
        if st.spans.len() != n {
            return if after { (st.active + 1).min(n - 1) } else { st.active.saturating_sub(1) };
        }
        let mut order: Vec<_> = (0..n).collect();
        order.sort_by(|a, b| st.spans[*a].0.total_cmp(&st.spans[*b].0));
        let at = order.iter().position(|i| *i == st.active).unwrap_or(0);
        order[if after { (at + 1).min(n - 1) } else { at.saturating_sub(1) }]
    }
    /// What screen readers say about a part while the arrow keys go through them.
    fn describe(&self, u: Unit, st: &FieldState, i: usize, cx: &AccessCx) -> accesskit::Node {
        let l = &self.locale;
        let name = match u {
            Unit::Year => &l.year,
            Unit::Month => &l.month,
            Unit::Day => &l.day,
            Unit::Hour => &l.hour,
            Unit::Minute => &l.minute,
            Unit::Second => &l.second,
            Unit::Half => &l.period,
        };
        let mut n = cx.node(accesskit::Role::SpinButton, name.clone());
        let (lo, hi) = self.range(u);
        n.set_numeric_value(self.get(u) as f64);
        n.set_min_numeric_value(lo as f64);
        n.set_max_numeric_value(hi as f64);
        n.set_value(match u {
            Unit::Month if self.named_months() => l.month(self.value.date).to_owned(),
            _ => self.text(u, (i == st.active).then_some(st.typed.as_str())),
        });
        if i == st.active {
            n.add_action(accesskit::Action::Increment);
            n.add_action(accesskit::Action::Decrement);
        }
        if let Some((a, b)) = st.spans.get(i) {
            let r = cx.bounds();
            n.set_bounds(crate::ui::access_rect(rect(r.x + a, r.y, b - a, r.h), cx.scale_factor()));
        }
        n
    }
    /// The room for all parts, with the longest month name, so that nothing moves while
    /// stepping.
    fn text_width(&self, cx: &mut LayoutCx<S>, font: &TextStyle) -> f32 {
        let mut width = |t: &str| cx.text(t, font, TextOptions::default()).size().w;
        let mut w = 0.0;
        let (two, four) = (width(&self.locale.digits("00")), width(&self.locale.digits("0000")));
        for p in self.parts() {
            w += width(p.mark()) + if p.has_gap() { width("a a") - width("aa") } else { 0.0 };
            w += match p.unit {
                Unit::Month if self.named_months() => {
                    self.locale.short_months.iter().map(|m| width(m)).fold(0.0, f32::max)
                }
                Unit::Half => width(&self.locale.am).max(width(&self.locale.pm)),
                Unit::Year => four,
                _ => two,
            };
        }
        if self.optional { w.max(width(&self.placeholder)) } else { w }
    }
    /// Index of the part at `x`, relative to the field.
    fn part_at(&self, st: &FieldState, x: f32) -> usize {
        let away = |s: &(f32, f32)| (s.0 - x).max(x - s.1).max(0.0);
        let near = st.spans.iter().enumerate().min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
        near.map_or(0, |(i, _)| i)
    }
}

/// Whether a letter belongs to Hebrew, Arabic or a related script.
fn is_right_to_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
}

impl<S: 'static> Widget<S> for Field<S> {
    type State = FieldState;

    fn build(&mut self, st: &mut FieldState, cx: &mut BuildCx<S>) {
        if cx.is_disabled() {
            // What was only half typed cannot be finished.
            st.open = false;
            st.typed.clear();
        }
        if let Some(content) = self.popover.take().filter(|_| st.open) {
            let panel = content().decor(Decor::new(22.0).glass(GlassKind::Panel));
            let panel = wrap(panel, EnvMod(Rc::new(on_new_surface)));
            let place = Placement::Anchored { side: Edge::Bottom, align: AnchorAlign::Start, gap: 6.0 };
            cx.overlay(Overlay::new(panel).placement(place));
        }
        if self.optional {
            let (set, visible) = (self.set.clone(), !self.empty && self.set.is_some() && !cx.is_disabled());
            let press = move |cx: &mut EventCx<S>| {
                if let Some(set) = &set {
                    cx.change(set, None);
                }
            };
            let owner = cx.id();
            cx.children.push(FieldButton::clear(owner, visible, Rc::new(press)));
        }
    }

    fn layout(&mut self, st: &mut FieldState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let env = cx.env().clone();
        let font = self.font(&env);
        let w = self.text_width(cx, &font);
        let h = env.size.height();
        let text = cx.text("0", &font, TextOptions::default());
        cx.set_baseline(Some(((h - text.size().h) / 2.0).round() + text.baseline()));
        let clear = if self.optional { cx.layout_child(0, Constraints::up_to(size(f32::INFINITY, h))).w } else { 0.0 };
        let s = c.clamp(size((env.size.padding() + w + clear + h).ceil(), h));
        let room = s.w - env.size.padding() - clear;
        // Where not even smaller text fits, the button leaves only a margin.
        let least = env.size.padding() * 0.6;
        let mut width = |size: f32| self.text_width(cx, &font.clone().size(size));
        st.button = if room - h < w && room - h < width(font.size * SMALLEST) { least } else { h };
        st.font_size = fitting(font.size, w, room - st.button, width);
        if self.optional {
            cx.place_child(0, pt(self.button(st, Rect::from_origin_size(Point::ZERO, s)).x - clear, 0.0));
        }
        s
    }

    fn paint(&mut self, st: &mut FieldState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let hovered = cx.is_hovered();
        let hover = cx.animate(&mut st.hover, hovered as u8 as f32, Spring::QUICK);
        let focused = cx.is_focused();
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        if env.disabled {
            // Nobody is going to finish it.
            st.typed.clear();
        }
        paint_quiet(cx, r, r.h / 2.0, 0.0, hover);

        let font = self.font(&env).size(st.font_size);
        let button = self.button(st, r);
        let end = if self.optional { cx.child_bounds(0).x } else { button.x };
        cx.scene.push_clip(rect(r.x, r.y, (end - r.x).max(0.0), r.h), 0.0);
        let mut x = r.x + env.size.padding();
        let space = {
            let a = cx.text("a a", &font, TextOptions::default()).size().w;
            a - cx.text("aa", &font, TextOptions::default()).size().w
        };
        if self.empty {
            let t = cx.text(&self.placeholder, &font, TextOptions::default());
            cx.scene.text(&t, pt(x, r.center().y - t.size().h / 2.0), Emphasis::Secondary.color(&env));
        }
        let parts = if self.empty { Vec::new() } else { self.parts() };
        let shown: Vec<_> = (0..parts.len())
            .map(|i| {
                let p = &parts[i];
                let active = focused && i == st.active && !env.disabled;
                let typed = (active && !st.typed.is_empty()).then_some(st.typed.as_str());
                let t = cx.text(&self.text(p.unit, typed), &font, TextOptions::default());
                let sep = cx.text(p.mark(), &font, TextOptions::default());
                (t, sep, if p.has_gap() { space } else { 0.0 }, active)
            })
            .collect();
        // Where each part and what follows it go.
        let mut at = vec![(0.0, 0.0); parts.len()];
        let rtl = env.direction.is_rtl();
        let mut first = 0;
        // Everything runs left to right if the names do, and otherwise at least numbers
        // without a space between them, such as 10:09. Arabic dates have a mark that turns
        // even those round.
        let names = if self.named_months() { &self.locale.short_months[0] } else { &self.locale.am };
        let names_rtl = names.contains(is_right_to_left);
        let ends = |p: &Part| p.after.contains('\u{200f}') || names_rtl && p.after.contains(char::is_whitespace);
        for group in parts.chunk_by(|a, _| !ends(a)) {
            let end = first + group.len();
            for n in first..end {
                let i = if rtl { first + end - 1 - n } else { n };
                let (t, sep, gap, _) = &shown[i];
                if rtl && i + 1 < end {
                    x += gap;
                    at[i].1 = x;
                    x += sep.size().w;
                }
                at[i].0 = x;
                x += t.size().w;
                if !rtl {
                    at[i].1 = x;
                    x += sep.size().w + gap;
                }
            }
            if rtl {
                let (_, sep, gap, _) = &shown[end - 1];
                at[end - 1].1 = x;
                x += sep.size().w + gap;
            }
            first = end;
        }
        st.spans.clear();
        for ((t, sep, _, active), (x, after)) in shown.iter().zip(at) {
            let s = t.size();
            let y = r.center().y - s.h / 2.0;
            let mut color = env.label();
            if *active {
                // Close enough to leave out the colon of a time.
                let mark = Rect::from_center_size(pt(x + s.w / 2.0, r.center().y), size(s.w + 3.0, s.h + 1.0));
                let (fill, ink) = env.tint_fill();
                cx.scene.fill(mark, 4.0, fill);
                color = ink;
            }
            cx.scene.text(t, pt(x, y), color);
            cx.scene.text(sep, pt(after, y), Emphasis::Secondary.color(&env));
            st.spans.push((x - r.x, x - r.x + s.w));
        }
        cx.scene.pop_clip();

        let i = env.size.icon_size();
        if button.w > i {
            let at = Rect::from_center_size(button.center() - pt(2.0, 0.0), Size::square(i));
            let color: Color = if st.open { env.tint_ink() } else { Emphasis::Secondary.color(&env) };
            cx.scene.icon(self.icon(), at, 2.0, color);
        }
        cx.paint_children();
        cx.scene.pop_opacity();
        cx.focus_ring(r, r.h / 2.0);
    }

    fn event(&mut self, st: &mut FieldState, cx: &mut EventCx<S>, e: &Event) {
        if let Event::OverlayDismissed(_) = e {
            st.open = false;
            cx.request_rebuild();
        }
        if cx.is_disabled() {
            return;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                // There is no keyboard for fingers, so they always get the popover.
                st.pressed = p.touch || self.button(st, cx.bounds()).contains(p.pos);
                let part = self.part_at(st, p.pos.x - cx.bounds().x);
                cx.focus();
                if !st.pressed && !self.empty {
                    self.activate(st, cx, part);
                }
                cx.capture_pointer();
                cx.stop();
            }
            Event::PointerUp(p) if std::mem::take(&mut st.pressed) && cx.bounds().contains(p.pos) => {
                self.open(st, cx);
            }
            Event::PointerCancel => st.pressed = false,
            Event::KeyDown(k) => {
                if self.key(st, cx, k) {
                    cx.stop();
                }
            }
            Event::FocusOut => {
                self.finish(st, cx);
                // Coming back starts from the front, unless only the popover was used.
                if !st.open {
                    st.active = 0;
                }
            }
            Event::Activate => self.open(st, cx),
            Event::Increment => self.step(st, cx, 1),
            Event::Decrement => self.step(st, cx, -1),
            Event::SetValue(v) => self.set_text(st, cx, v),
            _ => {}
        }
    }

    fn access(&self, st: &FieldState, cx: &AccessCx) -> Option<accesskit::Node> {
        let (role, value) = match self.kind {
            Kind::Date { .. } => (accesskit::Role::DateInput, self.locale.format_long(self.value.date)),
            Kind::Time { hour12, .. } => {
                let l = DateLocale { hour12, ..(*self.locale).clone() };
                (accesskit::Role::TimeInput, l.format_time(self.value.time))
            }
        };
        let mut n = cx.node(role, self.label.clone());
        n.set_value(if self.empty { self.placeholder.clone() } else { value });
        n.set_expanded(st.open);
        for a in [
            accesskit::Action::Click,
            accesskit::Action::Increment,
            accesskit::Action::Decrement,
            accesskit::Action::SetValue,
        ] {
            n.add_action(a);
        }
        let parts = if self.empty { Vec::new() } else { self.parts() };
        for (i, p) in parts.iter().enumerate() {
            let part = self.describe(p.unit, st, i, cx);
            let id = cx.child(i, part);
            if i == st.active {
                n.set_active_descendant(id);
            }
        }
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fits_in_fonts_that_get_wider_when_small() {
        // From one that shrinks in proportion to one that is much worse than any.
        for wider in [0.0, 0.01, 0.03, 0.05] {
            let width = |size: f32| 6.0 * size * (1.0 + (14.0 - size) * wider);
            for room in 40..100 {
                let room = room as f32;
                let size = fitting(14.0, width(14.0), room, width);
                let smallest = 14.0 * SMALLEST;
                assert!(width(size) <= room || size == smallest, "{wider}, {room}: {}", width(size));
                // Nor is it much smaller than it has to be.
                assert!(size == 14.0 || size == smallest || width(size) > room - 2.0, "{wider}, {room}: {size}");
            }
        }
    }
}
