use liquid_rust::*;

use crate::{Gallery, card, cards, setting};

/// Changes a setting for all windows at once.
fn change(set: impl Fn(&mut Settings) + 'static) -> impl Fn(&mut Gallery, &mut Cx) + 'static {
    move |app, cx| {
        set(&mut app.settings);
        cx.update_settings(&set);
    }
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
    let accents = [("Blue", k.blue), ("Purple", k.purple), ("Pink", k.pink), ("Orange", k.orange), ("Green", k.green)]
        .map(|(name, c)| {
            let selected = s.accent.unwrap_or(k.blue) == c;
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
    cards(vec![
        card(
            "Theme",
            cx,
            column((appearance.fill_width(), setting("Accent colour", row(accents).gap(10.0))))
                .gap(14.0)
                .items(Align::Stretch),
        ),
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
