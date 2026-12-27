//! Words, dates and numbers of components in the language and the region of the user.

use liquid_rust::*;

struct S {
    text: String,
    date: Date,
    time: Time,
    v: f64,
}
impl Default for S {
    fn default() -> Self {
        let (date, time) = (Date::new(2027, 3, 18).unwrap(), Time::hm(9, 41));
        S { text: String::new(), date, time, v: 1.5 }
    }
}
fn user(languages: &[&str], region: &str) -> Input {
    let languages = languages.iter().map(|l| l.to_string()).collect();
    Input::System(SystemSettings { languages, region: region.into(), ..Default::default() })
}
/// An app that knows the languages `own`, used by someone who reads `tag`.
fn harness(own: &[&str], tag: &str, view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    let mut h = Harness::with_size(S::default(), 420.0, 460.0, view);
    let languages = own.iter().map(|l| l.to_string()).collect();
    h.settings(Settings { languages, reduce_motion: true, ..Default::default() });
    let region = Locale::new(tag).region().to_owned();
    h.input(user(&[tag], &region));
    h.settle();
    h
}
fn fields(s: &S, _: &ViewCx) -> El<S> {
    column((
        text_field(bind!(s.text)).label("Text"),
        date_picker(bind!(s.date)).label("Date"),
        time_picker(bind!(s.time)).label("Time"),
    ))
    .gap(12.0)
    .el()
}

#[test]
fn an_app_in_one_language_is_not_half_translated() {
    let mut h = harness(&[], "de-DE", fields);
    let r = h.get("Text").rect;
    h.right_click(r.center());
    h.settle();
    h.get("Select all");
    h.key(NamedKey::Escape);
    h.settle();
    // Numbers belong to the user and not to the app.
    assert_eq!(h.get("Date").value.as_deref(), Some("Thursday, 18 March 2027"));
    assert_eq!(h.get("Time").value.as_deref(), Some("09:41"));
}

#[test]
fn words_follow_the_language_while_the_app_runs() {
    let view = |s: &S, cx: &ViewCx| {
        let title = if cx.locale.language() == "ar" { "نص" } else { "Text" };
        column((
            text_field(bind!(s.text)).label("Field"),
            text(title),
            button("Persian").on_press(|_: &mut S, cx: &mut Cx| cx.set_language(Some("fa"))),
            button("System").on_press(|_: &mut S, cx: &mut Cx| cx.set_language(None)),
        ))
        .items(Align::Start)
        .align(Align::Stretch)
        .el()
    };
    let mut h = harness(&["en", "de", "ar", "fa"], "de-AT", view);
    let menu = |h: &mut Harness<S>, word: &str| {
        let r = h.get("Field").rect;
        h.right_click(r.center());
        h.settle();
        h.get(word);
        h.key(NamedKey::Escape);
        h.settle();
    };
    menu(&mut h, "Alles auswählen");
    assert!(h.get("Text").rect.x < 60.0);
    // The interface turns round with the language.
    h.input(user(&["ar-EG", "de"], "EG"));
    h.settle();
    menu(&mut h, "تحديد الكل");
    assert!(h.get("نص").rect.right() > 360.0);
    h.click_label("Persian");
    h.settle();
    menu(&mut h, "انتخاب همه");
    h.click_label("System");
    h.settle();
    menu(&mut h, "تحديد الكل");
    h.input(user(&["pl"], "PL"));
    h.settle();
    menu(&mut h, "Select all");
}

#[test]
fn dates_and_times_are_typed_as_they_are_written() {
    let day = |m, d| Date::new(2028, m, d).unwrap();
    for (tag, date, time, want, at) in [
        ("en-US", "Dec 5 2028", "0515p", day(12, 5), Time::hm(17, 15)),
        ("en-GB", "05Dec2028", "1715", day(12, 5), Time::hm(17, 15)),
        ("de-DE", "05Dez2028", "1715", day(12, 5), Time::hm(17, 15)),
        // Two months begin with the same letters: march and may, june and july.
        ("fr-FR", "05juil2028", "1715", day(7, 5), Time::hm(17, 15)),
        ("fi-FI", "05122028", "1715", day(12, 5), Time::hm(17, 15)),
        ("ja-JP", "20281205", "1715", day(12, 5), Time::hm(17, 15)),
        ("ko-KR", "20281205", "오0515", day(12, 5), Time::hm(5, 15)),
        ("ko-KR", "20281205", "p0515", day(12, 5), Time::hm(17, 15)),
        ("ar-EG", "٠٥ديسمبر٢٠٢٨", "٠٥١٥م", day(12, 5), Time::hm(17, 15)),
        ("fa-IR", "۰۵دسامبر۲۰۲۸", "۱۷۱۵", day(12, 5), Time::hm(17, 15)),
        ("hi-IN", "05दिस2028", "०५१५p", day(12, 5), Time::hm(17, 15)),
    ] {
        let mut h = harness(&["en", tag], tag, fields);
        h.key(NamedKey::Tab);
        h.key(NamedKey::Tab);
        h.type_text(date);
        h.settle();
        assert_eq!(h.state.date, want, "{tag}");
        h.key(NamedKey::Tab);
        h.type_text(time);
        h.settle();
        assert_eq!(h.state.time, at, "{tag}");
        h.screenshot(&format!("typed-{tag}"));
    }
}

#[test]
fn dates_are_pasted_in_the_order_of_the_country() {
    for (tag, text) in
        [("en-GB", "05/12/2028"), ("en-US", "12/05/2028"), ("ja-JP", "2028年12月5日"), ("de", "2028-12-05")]
    {
        let mut h = harness(&["en", tag], tag, fields);
        h.key(NamedKey::Tab);
        h.key(NamedKey::Tab);
        h.set_clipboard(text);
        h.shortcut("cmd+v");
        assert_eq!(h.state.date, Date::new(2028, 12, 5).unwrap(), "{tag}: {text}");
    }
}

#[test]
fn numbers_in_components_follow_the_region() {
    let view = |s: &S, _: &ViewCx| {
        column((
            slider(0.0..=10.0, bind!(s.v)).label("Slider"),
            progress_bar(0.5).label("Progress"),
            line_chart([("a", 1.0), ("b", 12345.5)]).label("Chart"),
        ))
        .el()
    };
    let mut h = harness(&["en", "de", "fa"], "en-DE", view);
    let read =
        |h: &Harness<S>| ["Slider", "Progress", "Chart"].map(|name| h.get(name).value.clone().unwrap_or_default());
    assert_eq!(read(&h), ["1,5", "50%", "a 1, b 12.346"]);
    h.input(user(&["de"], "DE"));
    h.settle();
    assert_eq!(read(&h), ["1,5", "50\u{a0}%", "a 1, b 12.346"]);
    h.input(user(&["fa"], "IR"));
    h.settle();
    assert_eq!(read(&h), ["۱٫۵", "۵۰٪", "a ۱, b ۱۲٬۳۴۶"]);
}

const ALL: &str = "en ar cs da de es fa fi fr he hi hu id it ja ko nb nl pl pt pt-PT ru sv th tr uk vi zh-Hans zh-Hant";

#[test]
fn the_names_of_the_days_do_not_touch() {
    for tag in ALL.split(' ') {
        for width in [252.0, 200.0] {
            let h = harness(&[tag], tag, move |s, _| calendar(bind!(s.date)).width(width));
            // The title comes first, then the days of the week and those of the month.
            let texts: Vec<_> = h.drawn().into_iter().filter(|d| d.kind == "text").map(|d| d.rect).collect();
            let mut days: Vec<_> = texts.windows(7).find(|w| w.iter().all(|r| r.y == w[0].y)).unwrap().to_vec();
            days.sort_by(|a, b| a.x.total_cmp(&b.x));
            for w in days.windows(2) {
                assert!(w[1].x - w[0].right() > 3.0, "{tag}, {width} wide: {days:?}");
            }
        }
    }
}

#[test]
fn a_very_narrow_calendar_keeps_its_cells_apart() {
    for (tag, months) in [("en", false), ("ar", false), ("fi", true), ("pl", true)] {
        let mut h = harness(&[tag], tag, |s, _| calendar(bind!(s.date)).width(150.0));
        if months {
            h.click(pt(20.0, 14.0));
            h.settle();
        }
        let mut cells: Vec<_> = h.drawn().into_iter().filter(|d| d.kind == "text").map(|d| d.rect).skip(1).collect();
        cells.sort_by(|a, b| a.center().y.total_cmp(&b.center().y).then(a.x.total_cmp(&b.x)));
        assert!(cells.len() >= if months { 12 } else { 40 });
        for w in cells.windows(2).filter(|w| (w[0].center().y - w[1].center().y).abs() < 1.0) {
            assert!(w[1].x - w[0].right() > 1.5, "{tag}: {w:?}");
        }
    }
}

/// Everything that is written by the components themselves, to be looked at. Nothing may be
/// cut off in any language.
#[test]
fn components_have_room_for_every_language() {
    for tag in ALL.split(' ') {
        let mut h = Harness::with_size(S::default(), 780.0, 820.0, |s: &S, _| {
            let left = column((
                row((date_picker(bind!(s.date)).label("Date"), date_picker(bind!(s.date)).numeric().label("Numeric")))
                    .gap(8.0),
                time_picker(bind!(s.time)).seconds().label("Time"),
                time_picker(bind!(s.time)).hour12(true).label("Twelve"),
                calendar(bind!(s.date)),
                time_wheel(bind!(s.time)).hour12(true),
            ));
            let right = column((
                duration_wheel(std::time::Duration::from_secs(5400)).on_change(|_: &mut S, _, _| {}),
                gauge(0.0..=5000.0, 1234.5).label("Gauge").show_limits(),
                line_chart([("a", 1000.0), ("b", 12500.0), ("c", 7000.0)]).label("Chart").height(160.0),
                secure_field(bind!(s.text)).label("Password"),
                rating(s.v as f32).label("Rating"),
            ));
            row((left.gap(14.0).items(Align::Start).width(360.0), right.gap(14.0).items(Align::Stretch).flex(1.0)))
                .gap(20.0)
                .items(Align::Start)
                .padding(20.0)
        });
        h.settings(Settings { languages: vec![tag.into()], ..Default::default() });
        h.settle();
        h.screenshot(&format!("language-{tag}"));
    }
}

#[test]
fn shortcuts_name_the_keys_as_the_keyboard_does() {
    let keys = |tag: &str| {
        let h =
            harness(&["en", tag], tag, |_, _| column((kbd("ctrl+shift+delete"), kbd("alt+tab"), kbd("space"))).el());
        let all: Vec<_> = h.nodes().into_iter().filter(|n| n.role == accesskit::Role::Label).collect();
        all.into_iter().filter_map(|n| n.value).collect::<Vec<_>>().join(", ")
    };
    // Those of Apple have symbols.
    let [de, fr, en] = match cfg!(target_os = "macos") {
        true => ["⌃+⇧+⌦, ⌥+⇥, Leertaste", "⌃+⇧+⌦, ⌥+⇥, Espace", "⌃+⇧+⌦, ⌥+⇥, Space"],
        false => [
            "Strg+Umschalt+Entf, Alt+Tab, Leertaste",
            "Ctrl+Maj+Suppr, Alt+Tab, Espace",
            "Ctrl+Shift+Del, Alt+Tab, Space",
        ],
    };
    assert_eq!([keys("de-DE"), keys("fr-FR"), keys("en-GB")], [de, fr, en]);
}

#[test]
fn the_units_of_a_length_of_time_are_spoken_in_full() {
    let view = |_: &S, _: &ViewCx| duration_wheel(std::time::Duration::from_secs(5400)).seconds().el();
    let h = harness(&["de"], "de-DE", view);
    // They show the short forms.
    for unit in ["Stunden", "Minuten", "Sekunden"] {
        h.get(unit);
    }
}
