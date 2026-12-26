//! Keeps track of expenses: a table to sort and search, a form that checks what is typed,
//! undo, and a file that everything is saved to.
//!
//! `cargo run -p liquid-rust --example expenses`

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;

use liquid_rust::*;

const ID: &str = "org.example.Expenses";
const CATEGORIES: [&str; 4] = ["Travel", "Food", "Office", "Other"];

#[derive(Clone, Debug, PartialEq)]
pub struct Expense {
    pub id: u64,
    pub date: Date,
    pub payee: String,
    /// The position in `CATEGORIES`.
    pub category: usize,
    pub cents: u64,
}

/// What is in the form. The amount is still text here, since it may not be a number yet.
pub struct Draft {
    id: Option<u64>,
    date: Date,
    payee: String,
    category: usize,
    amount: String,
    /// Complaints are only shown after the first try to save.
    tried: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Overview,
    Expenses,
}

pub struct Book {
    pub today: Date,
    pub expenses: Vec<Expense>,
    pub history: History<Vec<Expense>>,
    pub page: Page,
    pub sidebar: bool,
    pub query: String,
    pub sort: Option<TableSort>,
    /// Which expenses the table shows, in this order. Worked out when something changes, so
    /// that rows only have to look it up.
    pub rows: Vec<usize>,
    pub selected: HashSet<u64>,
    pub draft: Option<Draft>,
    pub toasts: Toasts<Book>,
    /// `None` keeps everything in memory, for tests.
    pub file: Option<PathBuf>,
}

impl Book {
    pub fn new(today: Date, expenses: Vec<Expense>) -> Self {
        let mut book = Book {
            today,
            expenses,
            history: History::default(),
            page: Page::Overview,
            sidebar: true,
            query: String::new(),
            sort: Some(TableSort { column: 0, descending: true }),
            rows: Vec::new(),
            selected: HashSet::new(),
            draft: None,
            toasts: Toasts::default(),
            file: None,
        };
        book.arrange();
        book
    }
    fn arrange(&mut self) {
        let query = self.query.trim().to_lowercase();
        let (all, sort) = (&self.expenses, self.sort);
        self.rows = (0..all.len()).filter(|i| all[*i].payee.to_lowercase().contains(&query)).collect();
        self.rows.sort_by(|a, b| {
            let (a, b) = (&all[*a], &all[*b]);
            let order = match sort.map(|s| s.column) {
                Some(1) => a.payee.to_lowercase().cmp(&b.payee.to_lowercase()),
                Some(2) => CATEGORIES[a.category].cmp(CATEGORIES[b.category]),
                Some(3) => a.cents.cmp(&b.cents),
                _ => a.date.cmp(&b.date),
            };
            if sort.is_some_and(|s| s.descending) { order.reverse() } else { order }
        });
    }
    fn row(&self, i: usize) -> &Expense {
        &self.expenses[self.rows[i]]
    }
    /// Every change goes through here, which makes sure that it is saved and can be undone.
    fn change(&mut self, f: impl FnOnce(&mut Vec<Expense>)) {
        self.history.record(&self.expenses);
        f(&mut self.expenses);
        self.changed();
    }
    fn undo(&mut self) {
        self.history.undo(&mut self.expenses);
        self.changed();
    }
    fn redo(&mut self) {
        self.history.redo(&mut self.expenses);
        self.changed();
    }
    fn changed(&mut self) {
        self.arrange();
        let Some(file) = &self.file else { return };
        // So little is written that nobody will notice. For more, see `Cx::spawn`.
        if let Err(e) = std::fs::write(file, write(&self.expenses)) {
            self.toasts.push(toast("Could not save").message(e.to_string()).kind(ToastKind::Error));
        }
    }
    fn edit(&mut self, id: u64) {
        let Some(e) = self.expenses.iter().find(|e| e.id == id) else { return };
        self.draft = Some(Draft {
            id: Some(id),
            date: e.date,
            payee: e.payee.clone(),
            category: e.category,
            amount: format!("{}.{:02}", e.cents / 100, e.cents % 100),
            tried: false,
        });
    }
    fn add(&mut self) {
        let amount = String::new();
        self.draft =
            Some(Draft { id: None, date: self.today, payee: String::new(), category: 0, amount, tried: false });
    }
    fn delete(&mut self, gone: HashSet<u64>) {
        self.change(|all| all.retain(|e| !gone.contains(&e.id)));
        self.selected.clear();
        let what = if gone.len() == 1 { "Expense deleted".into() } else { format!("{} expenses deleted", gone.len()) };
        self.toasts.push(toast(what).icon(icons::TRASH).action("Undo", |book: &mut Book, _| book.undo()));
    }
}

/// One line for each expense. The payee comes last, because it may contain anything.
fn write(expenses: &[Expense]) -> String {
    expenses.iter().map(|e| format!("{}\t{}\t{}\t{}\n", e.date, e.category, e.cents, e.payee)).collect()
}
fn read(text: &str) -> Vec<Expense> {
    let line = |(id, line): (usize, &str)| {
        let mut parts = line.splitn(4, '\t');
        Some(Expense {
            id: id as u64,
            date: parts.next()?.parse().ok()?,
            category: parts.next()?.parse().ok().filter(|c| *c < CATEGORIES.len())?,
            cents: parts.next()?.parse().ok()?,
            payee: parts.next()?.into(),
        })
    };
    text.lines().enumerate().filter_map(line).collect()
}
fn money(cents: u64) -> String {
    format!("€{}", Locale::shared().number(cents as f64 / 100.0, 2))
}
/// Understands "12", "12.5" and "12,50".
fn cents(typed: &str) -> Option<u64> {
    let (whole, part) = typed.trim().split_once(['.', ',']).unwrap_or((typed.trim(), ""));
    if part.len() > 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part: u64 = format!("{part:0<2}").parse().ok()?;
    whole.parse::<u64>().ok()?.checked_mul(100)?.checked_add(part).filter(|c| *c > 0)
}

fn overview(book: &Book, cx: &ViewCx) -> El<Book> {
    let k = &cx.theme.colors;
    let colors = [k.blue, k.orange, k.green, k.purple];
    let months: Vec<Date> = (0..6).rev().map(|n| book.today.first_of_month().add_months(-n)).collect();
    // Everything below is about these six months.
    let sum = |from: Date, to: Date, category: usize| -> f32 {
        let of = book.expenses.iter().filter(|e| (from..=to).contains(&e.date) && e.category == category);
        of.map(|e| e.cents).sum::<u64>() as f32 / 100.0
    };
    let names = &DateLocale::shared().months;
    let bars = months.iter().map(|m| {
        let name: String = names[m.month() as usize - 1].chars().take(3).collect();
        (name, [0, 1, 2, 3].map(|c| sum(*m, m.last_of_month(), c)))
    });
    let parts = CATEGORIES.iter().enumerate().map(|(c, name)| (*name, sum(months[0], book.today.last_of_month(), c)));
    let euros = |v: f32| format!("€{}", Locale::shared().number(v.into(), 0));
    let total = |from: Date| (0..4).map(|c| sum(from, from.last_of_month(), c)).sum::<f32>();
    let tile = |title: &str, value: String| {
        card(column((text(title).secondary().single_line(), text(value).title().tabular())).gap(4.0)).flex(1.0)
    };
    let by_month = bar_chart(bars).series(CATEGORIES).stacked().colors(colors).format(euros).label("By month");
    let by_category = donut_chart(parts).colors(colors).format(euros).label("By category");
    let this = tile("This month", euros(total(months[5])));
    let last = tile("Last month", euros(total(months[4])));
    let average = tile("On average", euros(months.iter().map(|m| total(*m)).sum::<f32>() / 6.0));
    // Three next to each other would cut the numbers in two on a small phone.
    let totals = if cx.size.w < 420.0 {
        column((row((this,)), row((last, average)).gap(12.0))).gap(12.0).items(Align::Stretch)
    } else {
        row((this, last, average)).gap(12.0)
    };
    column((
        totals,
        card(column((text("By month").headline(), by_month)).gap(12.0).items(Align::Stretch)),
        card(column((text("By category").headline(), by_category)).gap(12.0).items(Align::Stretch)),
    ))
    .gap(16.0)
    .items(Align::Stretch)
    .el()
}

/// A table where there is room for one.
fn wide_list(book: &Book) -> El<Book> {
    let columns = [
        table_column("Date", |book: &Book, i| text(DateLocale::shared().format_short(book.row(i).date))).width(130.0),
        table_column("Payee", |book: &Book, i| text(&book.row(i).payee).single_line()).flex(2.0),
        table_column("Category", |book: &Book, i| text(CATEGORIES[book.row(i).category]).secondary()).width(120.0),
        table_column("Amount", |book: &Book, i| text(money(book.row(i).cents)).tabular())
            .width(110.0)
            .align(Align::End),
    ];
    table(columns.map(TableColumn::sortable), book.rows.len())
        .label("Expenses")
        .sort(bind!(book.sort).and_then(|book, _| book.arrange()))
        .selection_by_key(|book: &Book, i| book.row(i).id, bind!(book.selected))
        .on_activate(|book: &mut Book, i, _| book.edit(book.row(i).id))
        .row_menu(|book: &Book, i| {
            let id = book.row(i).id;
            menu([
                menu_item("Edit…").icon(icons::PENCIL).on_select(move |book: &mut Book, _| book.edit(id)),
                menu_item("Delete")
                    .icon(icons::TRASH)
                    .destructive()
                    .on_select(move |book: &mut Book, _| book.delete([id].into())),
            ])
        })
        .rows(|list| list.on_delete(|book, _| book.delete(book.selected.clone())))
        .el()
}

/// Two lines for each expense on narrow windows.
fn narrow_list(book: &Book) -> LazyList<Book> {
    lazy_list(book.rows.len(), |book: &Book, i| {
        let e = book.row(i);
        let when = format!("{} · {}", DateLocale::shared().format_short(e.date), CATEGORIES[e.category]);
        list_row(&e.payee).subtitle(when).detail(money(e.cents))
    })
    .label("Expenses")
    .separators()
    .row_key(|book: &Book, i| book.row(i).id)
    .on_activate(|book: &mut Book, i, _| book.edit(book.row(i).id))
    .swipe_actions(|book: &Book, i| {
        let id = book.row(i).id;
        let delete = swipe_action(icons::TRASH, "Delete").destructive();
        [delete.on_press(move |book: &mut Book, _| book.delete([id].into()))]
    })
}

fn save_draft(book: &mut Book, cx: &mut Cx) {
    let Some(d) = &mut book.draft else { return };
    d.tried = true;
    let Some(cents) = cents(&d.amount).filter(|_| !d.payee.trim().is_empty()) else {
        return cx.focus(if d.payee.trim().is_empty() { "payee" } else { "amount" });
    };
    let id = d.id.unwrap_or_else(|| book.expenses.iter().map(|e| e.id + 1).max().unwrap_or(0));
    let new = Expense { id, date: d.date, payee: d.payee.trim().into(), category: d.category, cents };
    book.draft = None;
    book.change(|all| match all.iter_mut().find(|e| e.id == id) {
        Some(e) => *e = new,
        None => all.push(new),
    });
}

fn editor(book: &Book, d: &Draft) -> El<Book> {
    let known: BTreeSet<&String> = book.expenses.iter().map(|e| &e.payee).collect();
    let payee = text_field(bind!(book.draft?.payee))
        .label("Payee")
        .placeholder("Who was paid?")
        .suggestions(known)
        .error((d.tried && d.payee.trim().is_empty()).then_some("Please enter a name."))
        .on_submit(save_draft);
    let amount = text_field(bind!(book.draft?.amount))
        .label("Amount")
        .placeholder("0.00")
        .error((d.tried && cents(&d.amount).is_none()).then_some("Please enter an amount, such as 12.50."))
        .on_submit(save_draft);
    let categories = CATEGORIES.into_iter().enumerate();
    column((
        payee.key("payee"),
        amount.key("amount"),
        segmented(categories, bind!(book.draft?.category)).label("Category"),
        row((text("Date"), spacer(), date_picker(bind!(book.draft?.date)).label("Date").max(book.today))),
        row((
            spacer(),
            button("Cancel").on_press(|book: &mut Book, _| book.draft = None),
            button("Save").prominent().on_press(save_draft),
        ))
        .gap(10.0),
    ))
    .gap(16.0)
    .items(Align::Stretch)
    .el()
}

pub fn view(book: &Book, cx: &ViewCx) -> El<Book> {
    let bar = |title: &str| {
        let undo = toolbar_button(icons::UNDO_2, "Undo").disabled(!book.history.can_undo());
        let redo = toolbar_button(icons::REDO_2, "Redo").disabled(!book.history.can_redo());
        let add = toolbar_button(icons::PLUS, "New expense").on_press(|book: &mut Book, _| book.add());
        toolbar(title).trailing(toolbar_group([
            undo.on_press(|book: &mut Book, _| book.undo()),
            redo.on_press(|book: &mut Book, _| book.redo()),
            add,
        ]))
    };
    let search = search_field(bind!(book.query).and_then(|book, _| book.arrange())).placeholder("Search");
    let nothing = match book.expenses.is_empty() {
        true => empty_state(icons::RECEIPT, "No expenses yet").message("Add the first one with the button above."),
        false => empty_state(icons::SEARCH, "Nothing found").message("No payee has this name."),
    };
    let page = match book.page {
        Page::Overview => scroll_page(bar("Overview"), overview(book, cx)).el(),
        Page::Expenses if book.rows.is_empty() => fixed_page(bar("Expenses"), nothing).pinned(search).el(),
        Page::Expenses if cx.is_compact() => list_page(bar("Expenses"), narrow_list(book)).pinned(search).el(),
        Page::Expenses => fixed_page(bar("Expenses"), wide_list(book)).pinned(search).el(),
    };
    let window = if cx.is_compact() {
        let tabs = [tab(Page::Overview, icons::CHART_PIE, "Overview"), tab(Page::Expenses, icons::RECEIPT, "Expenses")];
        tab_view(tabs, bind!(book.page), page).el()
    } else {
        let items = [
            sidebar_item(Page::Overview, "Overview").icon(icons::CHART_PIE),
            sidebar_item(Page::Expenses, "Expenses").icon(icons::RECEIPT).badge(book.expenses.len()),
        ];
        split_view(sidebar([sidebar_section("", items)], bind!(book.page)), page).shown(bind!(book.sidebar)).el()
    };
    let window = window
        .sheet_for(
            book.draft.as_ref(),
            |book: &mut Book, _| book.draft = None,
            |d| sheet(editor(book, d)).title(if d.id.is_some() { "Edit expense" } else { "New expense" }).width(420.0),
        )
        .shortcut("cmd+n", |book: &mut Book, _| book.add())
        .shortcut("cmd+z", |book: &mut Book, _| book.undo())
        .shortcut("cmd+shift+z", |book: &mut Book, _| book.redo());
    layers((window, toasts(&book.toasts, |book: &mut Book| &mut book.toasts)))
}

/// Something to look at before there are any real expenses.
pub fn samples(today: Date) -> Vec<Expense> {
    let payees =
        [("Night train", 0, 8900), ("Corner café", 1, 1240), ("Paper & Pen", 2, 2315), ("Hotel Miramar", 0, 14200)];
    let more = [("Noodle bar", 1, 1890), ("City bikes", 0, 450), ("Bookshop", 3, 3170), ("Farmers' market", 1, 2640)];
    let all = payees.into_iter().chain(more).cycle().take(48).enumerate();
    all.map(|(i, (payee, category, cents))| Expense {
        id: i as u64,
        date: today.add_days(-(i as i64 * 15 / 4)),
        payee: payee.into(),
        category,
        cents: cents + (i as u64 * 377) % 900,
    })
    .collect()
}

fn main() -> Result<(), AppError> {
    let (today, folder) = (Date::today(), data_folder(ID));
    let file = folder.join("expenses");
    let expenses = std::fs::read_to_string(&file).map_or_else(|_| samples(today), |text| read(&text));
    let book = Book { file: Some(file), ..Book::new(today, expenses) };
    App::new(book, view).title("Expenses").id(ID).remember_windows(folder.join("windows")).run()
}

#[test]
fn what_is_written_can_be_read() {
    let mut all = samples(Date::today());
    all[0].payee = "Tabs\tand, commas".into();
    assert_eq!(read(&write(&all)), all);
    assert_eq!(
        ["12", "12.5", " 0,07 ", "0", "1.234", "-1", "x"].map(cents),
        [Some(1200), Some(1250), Some(7), None, None, None, None]
    );
}
