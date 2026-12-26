use std::collections::HashSet;

use liquid_rust::*;

use crate::{Gallery, bar, board, page};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Form,
    Million,
    Table,
    Tree,
    Board,
}

pub struct State {
    kind: Kind,
    selected: Selection,
    /// By name, so that they stay selected when the table is sorted.
    planets: HashSet<&'static str>,
    sort: Option<TableSort>,
    /// Row numbers of the table in the order they are shown.
    order: Vec<usize>,
    open: HashSet<u32>,
    chosen: Option<u32>,
    notify: bool,
    sounds: bool,
    size: u8,
    advanced: bool,
}
impl Default for State {
    fn default() -> Self {
        State {
            kind: Kind::Form,
            selected: Default::default(),
            planets: HashSet::from(["Earth"]),
            sort: None,
            order: (0..PLANETS.len()).collect(),
            open: HashSet::from([1]),
            chosen: None,
            notify: true,
            sounds: false,
            size: 1,
            advanced: true,
        }
    }
}

const PLANETS: [(&str, f32, u32); 8] = [
    ("Mercury", 0.39, 0),
    ("Venus", 0.72, 0),
    ("Earth", 1.0, 1),
    ("Mars", 1.52, 2),
    ("Jupiter", 5.2, 95),
    ("Saturn", 9.54, 146),
    ("Uranus", 19.2, 28),
    ("Neptune", 30.1, 16),
];

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let kinds = [
        (Kind::Form, "Form"),
        (Kind::Million, "Long list"),
        (Kind::Table, "Table"),
        (Kind::Tree, "Tree"),
        (Kind::Board, "Board"),
    ];
    // The pages are built differently, so the focus has to be told to stay.
    let kind = bind!(app.lists.kind).and_then(|_, cx| cx.focus("kinds"));
    let switch = segmented(kinds, kind).label("Kind of list").align(Align::Center).key("kinds");
    if app.lists.kind == Kind::Form {
        return page(app, cx, column((switch, settings(app, cx))).gap(20.0).items(Align::Stretch));
    }
    let framed = |list: El<Gallery>| list.decor(Decor::new(20.0).fill(cx.theme.colors.surface).clip());
    let main = match app.lists.kind {
        Kind::Table => framed(planets(app)),
        Kind::Tree => framed(tree(app, cx)),
        Kind::Board => board::view(app, cx),
        _ => framed(million(app)),
    };
    fixed_page(bar(app, cx).inline_title(), column((switch, main.flex(1.0))).gap(16.0).items(Align::Stretch).fill())
        .margin(24.0)
        .el()
}

fn settings(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let k = &cx.theme.colors;
    let general = section(
        "Notifications",
        (
            form_row("Allow notifications", toggle("Allow notifications", bind!(app.lists.notify)).hide_label()),
            form_row("Sounds", toggle("Sounds", bind!(app.lists.sounds)).hide_label()).disabled(!app.lists.notify),
            form_row(
                "Text size",
                picker([(0, "Small"), (1, "Medium"), (2, "Large")], bind!(app.lists.size)).label("Text size"),
            ),
        ),
        "Rows, separators and headers line up by themselves.",
    );
    let places = section(
        "Places",
        (
            list_row("Photos").subtitle("12,480 items").icon_tile(icons::IMAGE, k.pink).detail("48 GB").chevron(),
            list_row("Music")
                .subtitle("Synced a minute ago")
                .icon_tile(icons::HEADPHONES, k.orange)
                .detail("9 GB")
                .chevron(),
            list_row("Documents").icon_tile(icons::FILE_TEXT, k.blue).detail("2 GB").chevron(),
        ),
        "",
    );
    let more = disclosure(
        "Advanced",
        bind!(app.lists.advanced),
        text("Anything can go in here. It folds away smoothly and gives its space back.").secondary(),
    );
    column((general, places, more))
        .gap(22.0)
        .items(Align::Stretch)
        .max_width(620.0)
        .position_in(Align::Center, Align::Start)
}

fn million(app: &Gallery) -> El<Gallery> {
    lazy_list(1_000_000, |app: &Gallery, i| {
        let detail = if app.lists.selected.contains(i) { "Selected" } else { "" };
        list_row(format!("Row {}", i + 1)).subtitle("One of a million, made when it comes into view").detail(detail)
    })
    .label("A million rows")
    .selection(bind!(app.lists.selected))
    .el()
}

fn planets(app: &Gallery) -> El<Gallery> {
    let planet = |app: &Gallery, i: usize| PLANETS[app.lists.order[i]];
    let sort = bind!(app.lists.sort).and_then(|app, _| {
        let Some(s) = app.lists.sort else { return };
        app.lists.order.sort_by(|a, b| {
            let (a, b) = (PLANETS[*a], PLANETS[*b]);
            let by = match s.column {
                0 => a.0.cmp(b.0),
                1 => a.1.total_cmp(&b.1),
                _ => a.2.cmp(&b.2),
            };
            if s.descending { by.reverse() } else { by }
        });
    });
    let columns = [
        table_column("Planet", move |app, i| text(planet(app, i).0).medium()).sortable().flex(2.0),
        table_column("Distance", move |app, i| text(format!("{} AU", planet(app, i).1)).tabular())
            .sortable()
            .align(Align::End),
        table_column("Moons", move |app, i| text(planet(app, i).2.to_string()).tabular()).sortable().align(Align::End),
    ];
    table(columns, PLANETS.len())
        .label("Planets")
        .sort(sort)
        .zebra()
        .selection_by_key(move |app, i| planet(app, i).0, bind!(app.lists.planets))
        .type_to_select(move |app, i| planet(app, i).0.to_owned())
        .el()
}

fn tree(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    // Every number has three children until the numbers get long.
    let children = |_: &Gallery, n: &u32| if *n < 1000 { (1..=3).map(|c| n * 10 + c).collect() } else { Vec::new() };
    let blue = cx.theme.colors.blue;
    outline([1, 2, 3], children, move |_, n| {
        let (i, c) = if *n < 1000 { (icons::FOLDER, blue) } else { (icons::FILE, Color::gray(0.55)) };
        row((icon(i).color(c), text(format!("{} {n}", if *n < 1000 { "Folder" } else { "File" }))))
    })
    .expanded(bind!(app.lists.open))
    .selection(bind!(app.lists.chosen))
    .el()
}
