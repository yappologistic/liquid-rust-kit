//! A small notebook: a search that marks what it finds and goes from match to match, a text
//! with headings that fills the window and a field that checks what is typed.
//!
//! `cargo run -p liquid-rust --example notes`

use std::ops::Range;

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
    /// In the open note.
    pub selected: Range<usize>,
    pub email: String,
    pub error: Option<String>,
    pub sent: Vec<String>,
    /// Why a file could not be opened or saved.
    pub problem: Option<String>,
}
impl Default for Notes {
    fn default() -> Self {
        let note = |title: &str, body: &str| Note { title: title.into(), body: body.into() };
        Notes {
            notes: vec![
                note(
                    "Weekend in the mountains",
                    "Take the early train on Friday and walk up from the valley.\n\n# Pack\n– rain jacket\n– head \
                     torch\n– the good chocolate 🍫\n\n# The hut\nIt is open until the end of the month. Breakfast is at \
                     seven, so nobody gets to sleep in.",
                ),
                note("Reading list", "The Dispossessed\nA Pattern Language\nPiranesi"),
                note("Pancakes", "2 eggs, 250 ml milk, 125 g flour, a pinch of salt.\nLet the batter rest."),
            ],
            open: 0,
            reading: false,
            query: String::new(),
            selected: 0..0,
            email: String::new(),
            error: None,
            sent: Vec::new(),
            problem: None,
        }
    }
}

/// Where the query is in a text, in any case.
fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    let (text, query) = (text.to_ascii_lowercase(), query.to_ascii_lowercase());
    let found = text.match_indices(&query).map(|(i, m)| i..i + m.len());
    found.filter(|r| !r.is_empty()).collect()
}

impl Notes {
    fn found(&self) -> Vec<usize> {
        let has = |n: &Note| [&n.title, &n.body].iter().any(|t| !matches(t, &self.query).is_empty());
        let all = self.notes.iter().enumerate();
        all.filter(|(_, n)| self.query.is_empty() || has(n)).map(|(i, _)| i).collect()
    }
    fn show(&mut self, i: usize) {
        (self.open, self.reading) = (i, true);
        self.selected = 0..0;
    }
    /// Selects the next match in the open note. The editor scrolls there by itself.
    fn find_next(&mut self, cx: &mut Cx) {
        let all = matches(&self.notes[self.open].body, &self.query);
        if !all.is_empty() {
            let next = all.iter().position(|r| r.start >= self.selected.end).unwrap_or(0);
            self.selected = all[next].clone();
            cx.announce(format!("Match {} of {}", next + 1, all.len()));
        }
    }
    fn add(&mut self, cx: &mut Cx) {
        self.notes.push(Note { title: String::new(), body: String::new() });
        self.show(self.notes.len() - 1);
        self.query.clear();
        cx.focus("title");
    }
    fn open(&mut self, cx: &mut Cx) {
        let dialog = FileDialog::new().filter("Text", ["txt", "md"]);
        cx.pick_file(dialog, |app: &mut Notes, path, _| match std::fs::read_to_string(&path) {
            Ok(body) => {
                let title = path.file_stem().unwrap_or_default().to_string_lossy().into();
                app.notes.push(Note { title, body });
                app.show(app.notes.len() - 1);
            }
            Err(e) => app.problem = Some(e.to_string()),
        });
    }
    fn save(&mut self, cx: &mut Cx) {
        let n = &self.notes[self.open];
        let dialog = FileDialog::new().filter("Text", ["txt"]).name(format!("{}.txt", n.title));
        let body = n.body.clone();
        cx.save_file(dialog, |app: &mut Notes, path, _| {
            app.problem = std::fs::write(path, body).err().map(|e| e.to_string());
        });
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
    list_detail(list(app), open, |app: &mut Notes, _| app.reading = false).list_width(250.0).alert_for(
        app.problem.as_ref(),
        |app: &mut Notes, _| app.problem = None,
        |why| dialog("This did not work").message(why),
    )
}

fn list(app: &Notes) -> PageView<Notes> {
    let found: std::rc::Rc<[usize]> = app.found().into();
    let new = icon_button(icons::SQUARE_PEN, "New note").hotkey("cmd+n").on_press(Notes::add);
    let open = icon_button(icons::FOLDER_OPEN, "Open a file").hotkey("cmd+o").on_press(Notes::open);
    let bar = toolbar("Notes").trailing(open).trailing(new);
    let page = if found.is_empty() {
        fixed_page(bar, empty_state(icons::SEARCH_X, "Nothing found").message("Try another word."))
    } else {
        let (rows, keys) = (found.clone(), found.clone());
        let open = Binding::new(Some(app.open), |app: &mut Notes, i: Option<usize>, _| {
            app.show(i.unwrap_or(app.open));
        });
        let rows = lazy_list(found.len(), move |app: &Notes, i| entry(&app.notes[rows[i]], &app.query));
        list_page(bar, rows.label("Notes").selection_by_key(move |_, i| keys[i], open))
    };
    let search = search_field(bind!(app.query)).placeholder("Search notes");
    page.pinned(search.on_submit(|app: &mut Notes, cx| app.find_next(cx)))
}

fn entry(n: &Note, query: &str) -> El<Notes> {
    let title = if n.title.is_empty() { "Untitled" } else { &n.title };
    // The line that was searched for, or else the first one.
    let found = n.body.lines().find(|l| !matches(l, query).is_empty());
    let line = found.or(n.body.lines().next()).unwrap_or("No text");
    let marked = |t: &str| text(t).highlights(matches(t, query)).single_line();
    column((marked(title).headline(), marked(line).footnote().secondary())).gap(2.0).padding((18.0, 8.0))
}

/// Lines that start with a `#` are headings.
fn headings(body: &str) -> Vec<TextSpan> {
    let style = TextStyle::new(18.0, 650.0).line_height(1.6);
    let lines = body.split_inclusive('\n').scan(0, |at, line| {
        *at += line.len();
        Some((*at - line.len()..*at, line.starts_with('#')))
    });
    lines.filter(|l| l.1).map(|(range, _)| TextSpan { range, style: style.clone(), color: None }).collect()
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
        .spans(headings(&n.body))
        .highlights(matches(&n.body, &app.query))
        .selection(bind!(app.selected))
        .plain();
    let count = match app.query.is_empty() {
        true => format!("{} words", n.body.split_whitespace().count()),
        false => format!("Matches: {}", matches(&n.body, &app.query).len()),
    };
    let email = text_field(app.email.clone())
        .on_change(|app: &mut Notes, v, _| {
            app.email = v.to_lowercase();
            app.error = None;
        })
        .on_submit(|app: &mut Notes, _| app.share())
        .icon(icons::MAIL)
        .placeholder("Share by email")
        .error(app.error.as_deref());
    let count = text(count).footnote().secondary().tabular().height(32.0).padding((0.0, 8.0));
    let share = row((
        if cx.is_compact() { email.flex(1.0) } else { email.width(280.0) },
        button("Share").bordered().on_press(|app: &mut Notes, _| app.share()),
        (!cx.is_compact()).then(spacer),
        count,
    ))
    .items(Align::Start);
    let page = column((
        title.key("title").padding((28.0, 4.0, 8.0, 28.0)),
        body.key("body").flex(1.0),
        share.padding((28.0, 14.0)),
    ))
    .gap(0.0)
    .items(Align::Stretch)
    // Each note has its own caret and undo history.
    .key(i);
    let save = icon_button(icons::DOWNLOAD, "Save as a file").hotkey("cmd+s").on_press(Notes::save);
    fixed_page(toolbar("").inline_title().trailing(save), page)
}

#[allow(dead_code)]
fn main() -> Result<(), AppError> {
    App::new(Notes::default(), view).title("Notes").size(860.0, 560.0).run()
}
