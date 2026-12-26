use std::collections::HashSet;

use liquid_rust::*;

use crate::wallpaper::Landscape;
use crate::{Gallery, bar, board, page};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Form,
    Million,
    Photos,
    Table,
    Tree,
    Board,
}

pub struct State {
    kind: Kind,
    selected: Selection,
    photos: Selection,
    /// By name, so that they stay selected when the table is sorted.
    planets: HashSet<&'static str>,
    sort: Option<TableSort>,
    /// Row numbers of the table in the order they are shown.
    order: Vec<usize>,
    open: HashSet<usize>,
    chosen: Option<usize>,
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
            photos: Default::default(),
            planets: HashSet::from(["Earth"]),
            sort: None,
            order: (0..PLANETS.len()).collect(),
            open: HashSet::from([0, 1, 9]),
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
        (Kind::Million, "List"),
        (Kind::Photos, "Grid"),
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
        Kind::Photos => photos(app, cx),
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
    )
    .footer("Rows, separators and headers line up by themselves.");
    let places = section(
        "Places",
        (
            list_row("Photos")
                .subtitle(format!("{} items", cx.locale.number(12_480.0, 0)))
                .icon_tile(icons::IMAGE, k.pink)
                .detail("48 GB")
                .chevron(),
            list_row("Music")
                .subtitle("Synced a minute ago")
                .icon_tile(icons::HEADPHONES, k.orange)
                .detail("9 GB")
                .chevron(),
            list_row("Documents").icon_tile(icons::FILE_TEXT, k.blue).detail("2 GB").chevron(),
        ),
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

/// Twelve years of photos, the newest first.
fn photos(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let taken = |i: usize| Date::clamped(2026, 5, 17).add_days(-(i as i64 / 12));
    let dates = cx.locale.dates().clone();
    let width = if cx.is_compact() { 84.0 } else { 118.0 };
    lazy_grid(width, 10.0, 50_000, |_: &Gallery, i| snapshot(i).clip(10.0))
        .section_title(move |_, i| dates.format_month(taken(i)))
        .label("Fifty thousand photos")
        .selection(bind!(app.lists.photos))
        .content_inset((0.0, 5.0, 24.0, 5.0))
        .el()
}
/// The same hills, each time in another light.
fn snapshot(i: usize) -> El<Gallery> {
    // Steps of the golden ratio, so that neighbours differ.
    let part = |k: f32| (i as f32 * 0.618_034 * k + k * 0.37).fract();
    let (hue, sun, warm) = (part(1.0), part(2.0), part(3.0));
    let sky = |h: f32, s: f32, v: f32| Color::from_hsv((hue + h) * 360.0, s, v);
    let hex = |c: Color| u32::from_str_radix(&c.to_hex()[1..7], 16).unwrap_or(0);
    let photo = Landscape {
        sky: [sky(0.0, 0.62, 0.62), sky(0.06, 0.45, 0.82), sky(0.12, 0.26, 0.93), sky(0.16, 0.22, 1.0)].map(hex),
        land: [sky(0.3 * warm, 0.42, 0.62), sky(0.3 * warm + 0.04, 0.6, 0.24)].map(hex),
        sun: (0.2 + 0.6 * sun, 0.35 + 0.35 * warm),
        stars: false,
    };
    photo.el()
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

/// The folders of a project by what is in them, each with how deep it is.
const FILES: [(u32, &str); 16] = [
    (0, "Garden"),
    (1, "Plans"),
    (2, "Beds in spring.pdf"),
    (2, "Beds in summer.pdf"),
    (2, "Pond.png"),
    (1, "Photos"),
    (2, "First tomatoes.jpg"),
    (2, "Bees.jpg"),
    (1, "Seeds to buy.txt"),
    (0, "Recipes"),
    (1, "Summer"),
    (2, "Cold cucumber soup.txt"),
    (2, "Peach cake.txt"),
    (1, "Bread.txt"),
    (0, "Letters"),
    (1, "To the landlord.txt"),
];

/// The rows right below one at `parent`.
fn inside(parent: usize) -> Vec<usize> {
    let depth = FILES[parent].0;
    let below = (parent + 1..FILES.len()).take_while(|i| FILES[*i].0 > depth);
    below.filter(|i| FILES[*i].0 == depth + 1).collect()
}

fn tree(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let blue = cx.theme.colors.blue;
    let roots: Vec<_> = (0..FILES.len()).filter(|i| FILES[*i].0 == 0).collect();
    outline(
        roots,
        |_: &Gallery, i: &usize| inside(*i),
        move |_, i| {
            let folder = !inside(*i).is_empty();
            let (kind, color) = if folder { (icons::FOLDER, blue) } else { (icons::FILE, Color::gray(0.55)) };
            row((icon(kind).color(color), text(FILES[*i].1)))
        },
    )
    .expanded(bind!(app.lists.open))
    .selection(bind!(app.lists.chosen))
    .el()
}
