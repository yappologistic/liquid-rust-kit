use liquid_rust::*;

use crate::{Gallery, card, cards, setting};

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
            "Language",
            cx,
            switch("Right to left", s.direction.is_rtl(), |s, v| {
                s.direction = if v { LayoutDirection::RightToLeft } else { LayoutDirection::LeftToRight }
            }),
        ),
    ])
}
