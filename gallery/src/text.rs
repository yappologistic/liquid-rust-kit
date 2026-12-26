use liquid_rust::*;

use crate::{Gallery, card, cards};

pub struct State {
    name: String,
    email: String,
    password: String,
    country: String,
    search: String,
    notes: String,
}
impl Default for State {
    fn default() -> Self {
        State {
            name: String::new(),
            email: "ada@lovelace".into(),
            country: String::new(),
            password: "correct horse".into(),
            search: String::new(),
            notes: "Text can hold any script: English, Ελληνικά, 日本語, हिन्दी, العربية and emoji 👩‍🚀🌈.\n\n\
                    Select words with a double click and paragraphs with a triple click. Undo works too."
                .into(),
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
    let s = &app.text;
    let valid = s.email.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.'));
    let error = (!valid && !s.email.is_empty()).then_some("Please enter a full address.");
    let account = card(
        "Fields",
        cx,
        column((
            text_field(bind!(app.text.name)).placeholder("Your name").label("Name").icon(icons::USER),
            text_field(bind!(app.text.email))
                .placeholder("Email")
                .label("Email")
                .icon(icons::MAIL)
                .clear_button()
                .error(error),
            secure_field(bind!(app.text.password)).placeholder("Password").label("Password").icon(icons::LOCK),
            text_field(bind!(app.text.country))
                .placeholder("Country")
                .label("Country")
                .icon(icons::GLOBE)
                .suggestions(COUNTRIES),
            search_field(bind!(app.text.search)).placeholder("Search").label("Search"),
            button("Create account").prominent().fill_width().disabled(s.name.is_empty() || !valid),
        ))
        .gap(10.0)
        .items(Align::Stretch),
    );
    let words = s.notes.split_whitespace().count();
    let editor = card(
        "Editor",
        cx,
        column((
            text_editor(bind!(app.text.notes)).label("Notes").min_lines(8).max_lines(14),
            text(format!("{words} words")).footnote().secondary().tabular(),
        ))
        .gap(8.0)
        .items(Align::Stretch),
    );
    cards(vec![account, editor])
}
