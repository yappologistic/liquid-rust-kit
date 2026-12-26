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
    /// In a narrow window, whether the open note covers the list.
    pub reading: bool,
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
            reading: false,
            query: String::new(),
            email: String::new(),
            error: None,
            sent: Vec::new(),
        }
    }
}

impl Notes {
    fn add(&mut self) {
        self.notes.push(Note { title: String::new(), body: String::new() });
        (self.open, self.reading) = (self.notes.len() - 1, true);
        self.query.clear();
    }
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
    let open = (app.reading || !cx.is_compact()).then(|| note(app, cx));
    list_detail(list(app), open, |app: &mut Notes, _| app.reading = false).list_width(250.0).el()
}

fn list(app: &Notes) -> PageView<Notes> {
    let query = app.query.to_lowercase();
    let is_found = |n: &Note| n.title.to_lowercase().contains(&query) || n.body.to_lowercase().contains(&query);
    let found: std::rc::Rc<[usize]> = (0..app.notes.len()).filter(|i| is_found(&app.notes[*i])).collect();
    let bar =
        toolbar("Notes").trailing(icon_button(icons::SQUARE_PEN, "New note").on_press(|app: &mut Notes, _| app.add()));
    let page = if found.is_empty() {
        fixed_page(bar, empty_state(icons::SEARCH_X, "Nothing found").message("Try another word."))
    } else {
        let (rows, keys) = (found.clone(), found.clone());
        let open = Binding::new(Some(app.open), |app: &mut Notes, i: Option<usize>, _| {
            (app.open, app.reading) = (i.unwrap_or(app.open), true);
        });
        let rows = lazy_list(found.len(), move |app: &Notes, i| entry(&app.notes[rows[i]]));
        list_page(bar, rows.label("Notes").selection_by_key(move |_, i| keys[i], open))
    };
    page.pinned(search_field(bind!(app.query)).placeholder("Search notes"))
}

fn entry(n: &Note) -> ListRow<Notes> {
    let title = if n.title.is_empty() { "Untitled" } else { &n.title };
    let first = n.body.lines().next().unwrap_or("No text");
    list_row(title).subtitle(first).single_line()
}

fn note(app: &Notes, cx: &ViewCx) -> PageView<Notes> {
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
    let email = text_field(app.email.clone())
        .on_change(|app: &mut Notes, v, _| {
            app.email = v.to_lowercase();
            app.error = None;
        })
        .on_submit(|app: &mut Notes, _| app.share())
        .icon(icons::MAIL)
        .placeholder("Share by email")
        .error(app.error.as_deref());
    let count = text(format!("{words} words")).footnote().secondary().tabular().height(32.0).padding((0.0, 8.0));
    let share = row((
        if cx.is_compact() { email.flex(1.0) } else { email.width(280.0) },
        button("Share").bordered().on_press(|app: &mut Notes, _| app.share()),
        (!cx.is_compact()).then(spacer),
        count,
    ))
    .items(Align::Start);
    let page = column((title.padding((28.0, 4.0, 8.0, 28.0)), body.key("body").flex(1.0), share.padding((28.0, 14.0))))
        .gap(0.0)
        .items(Align::Stretch)
        // Each note has its own caret and undo history.
        .key(i);
    fixed_page(toolbar("").inline_title(), page)
}

#[allow(dead_code)]
fn main() -> Result<(), AppError> {
    App::new(Notes::default(), view).title("Notes").size(860.0, 560.0).run()
}
