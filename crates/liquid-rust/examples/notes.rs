//! A small notebook: a search field, a title, a text that fills the window and a field
//! that checks what is typed.
//!
//! `cargo run -p liquid-rust --example notes`

use liquid_rust::*;

pub struct Note {
    pub title: String,
    pub body: String,
}

pub struct Notes {
    pub notes: Vec<Note>,
    pub open: usize,
    pub query: String,
    pub email: String,
    pub error: Option<String>,
    pub sent: Vec<String>,
}
impl Default for Notes {
    fn default() -> Self {
        let note = |title: &str, body: &str| Note { title: title.into(), body: body.into() };
        Notes {
            notes: vec![
                note(
                    "Weekend in the mountains",
                    "Take the early train on Friday and walk up from the valley.\n\nPack:\n– rain jacket\n– head \
                     torch\n– the good chocolate 🍫\n\nThe hut is open until the end of the month. Breakfast is at \
                     seven, so nobody gets to sleep in.",
                ),
                note("Reading list", "The Dispossessed\nA Pattern Language\nPiranesi"),
                note("Pancakes", "2 eggs, 250 ml milk, 125 g flour, a pinch of salt.\nLet the batter rest."),
            ],
            open: 0,
            query: String::new(),
            email: String::new(),
            error: None,
            sent: Vec::new(),
        }
    }
}

impl Notes {
    fn share(&mut self) {
        let valid = self.email.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.'));
        if valid {
            self.sent.push(std::mem::take(&mut self.email));
        } else {
            self.error = Some("This does not look like an email address.".into());
        }
    }
}

pub fn view(app: &Notes, cx: &ViewCx) -> El<Notes> {
    row((sidebar(app, cx).width(230.0), divider().vertical(), note(app).flex(1.0)))
        .gap(0.0)
        .items(Align::Stretch)
        .fill()
}

fn sidebar(app: &Notes, cx: &ViewCx) -> El<Notes> {
    let query = app.query.to_lowercase();
    let found = app.notes.iter().enumerate().filter(|(_, n)| {
        query.is_empty() || n.title.to_lowercase().contains(&query) || n.body.to_lowercase().contains(&query)
    });
    let list: Vec<_> = found
        .map(|(i, n)| {
            let fill = if i == app.open { cx.theme.colors.fill } else { Color::TRANSPARENT };
            entry(n, i).background(fill, 9.0)
        })
        .collect();
    let empty = list.is_empty().then(|| text("Nothing found").callout().secondary().padding(12.0));
    column((search_field(bind!(app.query)).placeholder("Search notes"), column(list).gap(2.0), empty))
        .gap(12.0)
        .items(Align::Stretch)
        .padding(14.0)
}

fn entry(n: &Note, i: usize) -> El<Notes> {
    let title = if n.title.is_empty() { "Untitled" } else { &n.title };
    let first = n.body.lines().next().unwrap_or("No text");
    let label = column((text(title).headline().single_line(), text(first).footnote().secondary().single_line()));
    label.gap(2.0).padding((10.0, 8.0)).fill_width().on_tap(move |app: &mut Notes, _| {
        app.open = i;
    })
}

fn note(app: &Notes) -> El<Notes> {
    let i = app.open;
    let n = &app.notes[i];
    let title = text_field(n.title.clone())
        .on_change(move |app: &mut Notes, v, _| app.notes[i].title = v)
        // Enter goes on to the text.
        .on_submit(|_, cx| cx.focus("body"))
        .placeholder("Title")
        .max_length(60)
        .text_style(TextStyle::new(24.0, 700.0).tracking(-0.2))
        .plain();
    let body = text_editor(n.body.clone())
        .on_change(move |app: &mut Notes, v, _| app.notes[i].body = v)
        .placeholder("Start writing…")
        .label("Note")
        .text_style(TextStyle::new(15.0, 400.0).line_height(1.5))
        .tab_inserts("\t")
        .content_padding((28.0, 4.0))
        .plain();
    let words = n.body.split_whitespace().count();
    let share = row((
        text_field(app.email.clone())
            .on_change(|app: &mut Notes, v, _| {
                app.email = v.to_lowercase();
                app.error = None;
            })
            .on_submit(|app: &mut Notes, _| app.share())
            .icon(icons::MAIL)
            .placeholder("Share by email")
            .error(app.error.as_deref())
            .width(280.0),
        button("Share").bordered().on_press(|app: &mut Notes, _| app.share()),
        spacer(),
        text(format!("{words} words")).footnote().secondary().tabular().height(32.0).padding((0.0, 8.0)),
    ))
    .items(Align::Start);
    column((title.padding((28.0, 24.0, 8.0, 28.0)), body.key("body").flex(1.0), share.padding((28.0, 14.0))))
        .gap(0.0)
        .items(Align::Stretch)
        // Each note has its own caret and undo history.
        .key(i)
}

#[allow(dead_code)]
fn main() -> Result<(), AppError> {
    App::new(Notes::default(), view).title("Notes").size(860.0, 560.0).run()
}
