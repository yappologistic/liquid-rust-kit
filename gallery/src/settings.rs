use liquid_rust::*;

use crate::{Gallery, card, cards, setting};

/// What the controls that show the chosen look are set to.
pub struct Sample {
    position: f32,
    repeat: bool,
    days: DateRange,
}
impl Default for Sample {
    fn default() -> Self {
        let day = |d| Date::new(2027, 3, d).unwrap_or_default();
        Sample { position: 0.4, repeat: true, days: DateRange::new(day(9), day(13)) }
    }
}

/// Changes a setting for all windows at once.
fn change(set: impl Fn(&mut Settings) + 'static) -> impl Fn(&mut Gallery, &mut Cx) + 'static {
    move |app, cx| {
        set(&mut app.settings);
        cx.update_settings(&set);
    }
}

/// What the command palette offers.
pub fn commands(app: &Gallery) -> Menu<Gallery> {
    let looks = [("System", None), ("Light", Some(Appearance::Light)), ("Dark", Some(Appearance::Dark))];
    let looks = looks.map(|(name, a)| {
        menu_item(name).selected(app.settings.appearance == a).on_select(change(move |s| s.appearance = a))
    });
    menu(looks)
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let (s, k) = (&app.settings, &cx.theme.colors);
    let appearance = segmented(
        [
            (None, icons::MONITOR, "System"),
            (Some(Appearance::Light), icons::SUN, "Light"),
            (Some(Appearance::Dark), icons::MOON, "Dark"),
        ],
        s.appearance,
    )
    .label("Appearance")
    .on_change(|app, v, cx| change(move |s| s.appearance = v)(app, cx));
    // Always those of the light theme, or none would be chosen after changing to the dark one.
    let all = Theme::light().colors;
    let accents =
        [("Blue", all.blue), ("Purple", all.purple), ("Pink", all.pink), ("Orange", all.orange), ("Green", all.green)];
    let accents = accents.map(|(name, c)| {
        let selected = s.accent.unwrap_or(all.blue) == c;
        icon_button(icons::CHECK, name)
            .plain()
            .on_press(change(move |s| s.accent = Some(c)))
            .foreground(if selected { c.on_color() } else { c })
            .size(28.0, 28.0)
            .background(c, Corners::CAPSULE)
    });
    let switch = |label: &str, on: bool, set: fn(&mut Settings, bool)| {
        let t = toggle(label, on).hide_label();
        setting(label, t.on_change(move |app: &mut Gallery, v, cx| change(move |s| set(s, v))(app, cx)))
    };
    // Both looks with the accent colour, next to each other.
    let looks = [Appearance::Light, Appearance::Dark].map(|a| {
        let ring = if cx.theme.appearance == a { k.accent } else { Color::TRANSPARENT };
        let pick = change(move |s| s.appearance = Some(a));
        let name = if a == Appearance::Dark { "Dark look" } else { "Light look" };
        let look = miniature(&cx.theme.with_appearance(a)).clip(12.0).border(1.0, k.separator, 12.0);
        look.padding(4.0).border(2.0, ring, 16.0).access_label(name).on_tap(pick)
    });
    cards(vec![
        card(
            "Theme",
            cx,
            column((
                grid_columns(2, 12.0, looks),
                appearance.fill_width(),
                setting("Accent colour", row(accents).gap(10.0)),
            ))
            .gap(14.0)
            .items(Align::Stretch),
        ),
        song(app, cx),
        card(
            "Accessibility",
            cx,
            column((
                switch("Reduce motion", cx.theme.reduce_motion, |s, v| s.reduce_motion = v),
                switch("Reduce transparency", cx.theme.reduce_transparency, |s, v| s.reduce_transparency = v),
                switch("Increase contrast", cx.theme.increase_contrast, |s, v| s.increase_contrast = v),
            ))
            .gap(8.0)
            .items(Align::Stretch),
        ),
        card("Holidays", cx, calendar(bind!(app.sample.days))),
        card(
            "Language of components",
            cx,
            column((
                setting("Words", choice("Words", &LANGUAGES, &s.language, |s, v| s.language = v)),
                setting("Dates and numbers", choice("Dates and numbers", &REGIONS, &s.region, |s, v| s.region = v)),
                switch("Right to left", cx.direction.is_rtl(), |s, v| {
                    s.direction = Some(if v { LayoutDirection::RightToLeft } else { LayoutDirection::LeftToRight })
                }),
            ))
            .gap(8.0)
            .items(Align::Stretch),
        ),
    ])
}

/// All languages that components speak, by the names they have themselves.
const LANGUAGES: [(&str, &str); 29] = [
    ("id", "Bahasa Indonesia"),
    ("cs", "Čeština"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("hu", "Magyar"),
    ("nl", "Nederlands"),
    ("nb", "Norsk bokmål"),
    ("pl", "Polski"),
    ("pt", "Português (Brasil)"),
    ("pt-PT", "Português (Portugal)"),
    ("fi", "Suomi"),
    ("sv", "Svenska"),
    ("vi", "Tiếng Việt"),
    ("tr", "Türkçe"),
    ("ru", "Русский"),
    ("uk", "Українська"),
    ("he", "עברית"),
    ("ar", "العربية"),
    ("fa", "فارسی"),
    ("hi", "हिन्दी"),
    ("th", "ไทย"),
    ("ko", "한국어"),
    ("ja", "日本語"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
];
const REGIONS: [(&str, &str); 10] = [
    ("BR", "Brazil"),
    ("EG", "Egypt"),
    ("FR", "France"),
    ("DE", "Germany"),
    ("IN", "India"),
    ("JP", "Japan"),
    ("SE", "Sweden"),
    ("CH", "Switzerland"),
    ("GB", "United Kingdom"),
    ("US", "United States"),
];

/// A menu of tags with their names, or what the system says.
fn choice(
    label: &str,
    all: &[(&str, &str)],
    now: &Option<String>,
    set: fn(&mut Settings, Option<String>),
) -> impl View<Gallery> {
    let named = all.iter().map(|(tag, name)| (Some(tag.to_string()), name.to_string()));
    picker([(None, "System".to_owned())].into_iter().chain(named), now.clone())
        .label(label)
        .on_change(move |app: &mut Gallery, v, cx| change(move |s| set(s, v.clone()))(app, cx))
}

/// A small picture of a window in a theme.
fn miniature(t: &Theme) -> El<Gallery> {
    let k = &t.colors;
    let line = |width: f32, c: Color| View::<Gallery>::background((), c, 3.0).size(width, 6.0);
    let side = column((line(26.0, k.accent), line(34.0, k.fill), line(22.0, k.fill), line(30.0, k.fill)));
    let text = column((line(58.0, k.label), line(78.0, k.secondary_label), line(66.0, k.secondary_label)));
    let button = View::<Gallery>::background((), k.accent, Corners::CAPSULE).size(36.0, 14.0);
    let content = column((text.gap(7.0), button)).gap(12.0).padding(12.0).background(k.surface, 8.0).fill();
    row((side.gap(9.0).padding((14.0, 4.0, 0.0, 8.0)), content.flex(1.0)))
        .gap(4.0)
        .items(Align::Stretch)
        .padding(6.0)
        .height(104.0)
        .background(k.background, 0.0)
}

/// Something of everything that uses the accent colour.
fn song(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let song = row((
        crate::wallpaper::DUNES.size(52.0, 52.0).clip(10.0),
        column((text("Slow light").headline(), text("The Dunes").footnote().secondary())).gap(2.0).flex(1.0),
        badge("New"),
    ));
    card(
        "This is how it looks",
        cx,
        column((
            song.gap(12.0),
            slider(0.0..=1.0, bind!(app.sample.position)).label("Position"),
            row((
                checkbox("Repeat", bind!(app.sample.repeat)),
                spacer(),
                button("Lyrics").plain(),
                button("Play").icon(icons::PLAY).prominent(),
            ))
            .gap(10.0),
        ))
        .gap(14.0)
        .items(Align::Stretch),
    )
}
