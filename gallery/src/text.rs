use liquid_rust::*;

use crate::{Gallery, card, cards};

pub struct State {
    name: String,
    email: String,
    password: String,
    country: String,
    city: String,
    note: String,
    reply: String,
    /// What was said, and whether I said it.
    chat: Vec<(bool, String)>,
}
impl Default for State {
    fn default() -> Self {
        State {
            name: "Ada Lovelace".into(),
            email: "ada@lovelace".into(),
            country: String::new(),
            password: "correct horse".into(),
            city: "o".into(),
            note: "Pack light. The train leaves at 7:42 from platform 9.\n\n\
                   Words to learn: Ελληνικά, 日本語, हिन्दी, العربية, and of course 👩‍🚀🌈.\n\n\
                   A double click selects a word, a triple click a paragraph. Undo works too."
                .into(),
            reply: String::new(),
            chat: vec![
                (false, "Are you on the train yet?".into()),
                (true, "Just found my seat. The view is wonderful!".into()),
                (false, "Send a picture when you see the lake.".into()),
            ],
        }
    }
}

const COUNTRIES: [&str; 14] = [
    "Argentina",
    "Australia",
    "Brazil",
    "Canada",
    "Egypt",
    "France",
    "Germany",
    "Iceland",
    "India",
    "Japan",
    "Kenya",
    "New Zealand",
    "Norway",
    "Portugal",
];

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    cards(vec![account(app, cx), note(app, cx), chat(app, cx), cities(app, cx)])
}

fn account(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.text;
    let valid = s.email.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.'));
    let error = (!valid && !s.email.is_empty()).then_some("Please enter a full address.");
    let email = text_field(bind!(app.text.email)).placeholder("Email").label("Email").icon(icons::MAIL);
    let create = |a: &mut Gallery, _: &mut Cx| {
        a.toasts.push(toast("Welcome aboard").message("Your account is ready.").kind(ToastKind::Success));
    };
    // Shows links in a text.
    let read = |what: &'static str| {
        move |a: &mut Gallery, _: &mut Cx| {
            a.toasts.push(toast(what));
        }
    };
    let terms = text("By creating one you accept the terms and the privacy notice.")
        .footnote()
        .secondary()
        .link(31..36, read("The terms: be kind."))
        .link(45..59, read("Privacy: nothing leaves this window."));
    card(
        "Create an account",
        cx,
        column((
            text_field(bind!(app.text.name)).placeholder("Your name").label("Name").icon(icons::USER),
            email.clear_button().error(error),
            secure_field(bind!(app.text.password)).placeholder("Password").label("Password").icon(icons::LOCK),
            text_field(bind!(app.text.country))
                .placeholder("Country")
                .label("Country")
                .icon(icons::GLOBE)
                .suggestions(COUNTRIES),
            button("Create account").prominent().on_press(create).fill_width().disabled(s.name.is_empty() || !valid),
            terms,
        ))
        .gap(12.0)
        .items(Align::Stretch),
    )
}

fn note(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.text;
    let words = s.note.split_whitespace().count();
    card(
        "Travel notes",
        cx,
        column((
            text_editor(bind!(app.text.note)).label("Travel notes").min_lines(7).max_lines(14),
            text(format!("{words} words")).footnote().secondary().tabular(),
        ))
        .gap(8.0)
        .items(Align::Stretch),
    )
}

fn chat(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.text;
    let (blue, white) = cx.theme.fill_color(cx.theme.colors.accent);
    let bubble = |(mine, what): &(bool, String)| {
        let (fill, ink) = if *mine { (blue, white) } else { (cx.theme.colors.fill, cx.theme.colors.label) };
        let what = text(what.as_str()).color(ink).padding((14.0, 8.0)).background(fill, 18.0).max_width(250.0);
        what.position_in(if *mine { Align::End } else { Align::Start }, Align::Start)
    };
    let send = |a: &mut Gallery, _: &mut Cx| {
        let reply = std::mem::take(&mut a.text.reply);
        if !reply.trim().is_empty() {
            a.text.chat.push((true, reply));
        }
    };
    let field = text_field(bind!(app.text.reply)).placeholder("Message").label("Message").on_submit(send);
    card(
        "Messages",
        cx,
        column((
            // A selection can run from one message to the next.
            selection_area(column(s.chat.iter().map(bubble).collect::<Vec<_>>()).gap(6.0).items(Align::Stretch)),
            row((
                field.flex(1.0),
                icon_button(icons::ARROW_UP, "Send").prominent().on_press(send).disabled(s.reply.trim().is_empty()),
            )),
        ))
        .gap(14.0)
        .items(Align::Stretch),
    )
}

fn cities(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.text;
    const CITIES: [(&str, &str); 12] = [
        ("Kyoto", "Japan"),
        ("Oslo", "Norway"),
        ("Porto", "Portugal"),
        ("Toronto", "Canada"),
        ("Lisbon", "Portugal"),
        ("Nairobi", "Kenya"),
        ("Bogotá", "Colombia"),
        ("Wellington", "New Zealand"),
        ("Istanbul", "Türkiye"),
        ("Vienna", "Austria"),
        ("Mumbai", "India"),
        ("Seattle", "United States"),
    ];
    let wanted = s.city.trim().to_lowercase();
    let found = CITIES.iter().filter(|c| c.0.to_lowercase().contains(&wanted)).take(4);
    let rows: Vec<_> = found
        .map(|(city, country)| {
            let place = icon(icons::MAP_PIN).size(16.0).color(cx.theme.text_color(cx.theme.colors.accent));
            let typed = city.to_lowercase().find(&wanted).map(|at| at..at + wanted.len());
            row((place, text(*city).highlights(typed).flex(1.0), text(*country).secondary()))
                .min_height(34.0)
                .key(*city)
        })
        .collect();
    let list = if rows.is_empty() {
        empty_state(icons::MAP_PIN_OFF, "No such city").message("Try another name.").el()
    } else {
        column(rows).gap(0.0).items(Align::Stretch).el()
    };
    card(
        "Where to?",
        cx,
        column((search_field(bind!(app.text.city)).placeholder("Search cities").label("Search cities"), list))
            .gap(8.0)
            .items(Align::Stretch),
    )
}
