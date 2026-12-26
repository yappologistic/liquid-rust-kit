//! A library of photos, in which everything that opens has something to do.

use std::collections::{HashMap, HashSet};

use liquid_rust::*;

use crate::wallpaper::{DUNES, Landscape};
use crate::{Gallery, setting};

pub struct State {
    /// Positions in `PHOTOS`, in the order they are shown.
    photos: Vec<usize>,
    chosen: usize,
    favourites: HashSet<usize>,
    by_name: bool,
    albums: Vec<String>,
    /// Which album photos are in, if any.
    places: HashMap<usize, usize>,
    /// The name of the new album.
    album: String,
    making: bool,
    shared: bool,
    details: bool,
    moving: bool,
    deleting: bool,
}
impl Default for State {
    fn default() -> Self {
        State {
            photos: (0..PHOTOS.len()).collect(),
            chosen: 0,
            favourites: HashSet::from([1, 6]),
            by_name: false,
            albums: vec!["Holidays".into()],
            places: HashMap::new(),
            album: String::new(),
            making: false,
            shared: true,
            details: false,
            moving: false,
            deleting: false,
        }
    }
}

const PHOTOS: [(&str, &str, Landscape); 15] = [
    ("Slow light", "Today", DUNES),
    ("Blue hour", "Today", photo([0x0B1B3B, 0x27528A, 0x7FB2D6, 0xF3D6C0], [0x3E6A94, 0x0A1A30], 0.24, 0.62)),
    ("Tea fields", "Yesterday", photo([0x6FC3E0, 0xA9DDEA, 0xE8F3D8, 0xFFF1C2], [0x86C365, 0x1C5538], 0.70, 0.30)),
    ("Red rock", "Yesterday", photo([0x2F7BC0, 0x7FB4DE, 0xF2D9C2, 0xFCE3C4], [0xE08A55, 0x7A2E1F], 0.30, 0.34)),
    ("Polar night", "24 March", photo([0x050A1E, 0x0E2A4A, 0x1E6F6B, 0x7BE0B0], [0x274B63, 0x060D1C], 0.55, 0.95)),
    ("Lavender", "24 March", photo([0x8D7CC9, 0xE59BB8, 0xF7C6B6, 0xFFE0C2], [0xA97BD1, 0x3F2370], 0.62, 0.56)),
    ("Salt lake", "21 March", photo([0xF7A9A0, 0xFAD0BE, 0xE9E3F0, 0xBFD8F0], [0xB9A9D2, 0x55599A], 0.40, 0.44)),
    ("Morning fog", "20 March", photo([0x9DB8C2, 0xC7D5D6, 0xEDE6DA, 0xFBF1E0], [0x9FB4B4, 0x2C4850], 0.78, 0.46)),
    ("Last ferry", "20 March", photo([0x1B2A5A, 0x50468C, 0xC9698B, 0xFFB08A], [0x5A5F9E, 0x14183A], 0.36, 0.62)),
    ("Wheat", "18 March", photo([0x4C9BD6, 0x9ACBEA, 0xF4EBCF, 0xFFE3A0], [0xE9B94F, 0x8A5A1C], 0.80, 0.36)),
    ("Pine ridge", "18 March", photo([0x274B5C, 0x5E8C90, 0xC7D0B0, 0xF6DDA4], [0x4F8277, 0x0C2A2C], 0.28, 0.52)),
    ("Heather", "16 March", photo([0x5B6BB5, 0xB79AD0, 0xF3BFC6, 0xFFE4C8], [0xC76B98, 0x4A1F4C], 0.66, 0.60)),
    ("Low tide", "15 March", photo([0x2E8FA8, 0x7EC8CC, 0xE6EBD2, 0xFFDDB0], [0x6FB7B0, 0x17505E], 0.22, 0.40)),
    ("Ember", "12 March", photo([0x2A1030, 0x7C1F3F, 0xE2552F, 0xFFB347], [0x8E2B32, 0x22081A], 0.50, 0.64)),
    ("First snow", "9 March", photo([0x7C9CC8, 0xB6CBE4, 0xE3E8F1, 0xFBE9E2], [0xDDE6F2, 0x7F96BC], 0.74, 0.50)),
];
const fn photo(sky: [u32; 4], land: [u32; 2], x: f32, y: f32) -> Landscape {
    Landscape { sky, land, sun: (x, y), stars: false }
}

fn say(app: &mut Gallery, what: impl Into<String>) {
    app.toasts.push(toast(what).kind(ToastKind::Success));
}
impl State {
    fn sort(&mut self) {
        self.photos.sort_by_key(|i| (if self.by_name { PHOTOS[*i].0 } else { "" }, *i));
    }
}
fn delete(app: &mut Gallery, _: &mut Cx) {
    let s = &mut app.overlays;
    let photo = s.chosen;
    let Some(at) = s.photos.iter().position(|p| *p == photo) else { return };
    s.photos.remove(at);
    // The next one is chosen, or else the one before.
    s.chosen = s.photos.get(at).or(s.photos.last()).copied().unwrap_or(0);
    let deleted = toast(format!("“{}” deleted", PHOTOS[photo].0)).icon(icons::TRASH);
    app.toasts.push(deleted.undo(move |app: &mut Gallery, _| {
        app.overlays.photos.push(photo);
        app.overlays.sort();
        app.overlays.chosen = photo;
    }));
}
fn move_to(app: &mut Gallery, album: usize) {
    let s = &mut app.overlays;
    s.places.insert(s.chosen, album);
    let to = format!("Moved to {}", s.albums[album]);
    say(app, to);
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.overlays;
    let photos = s.photos.iter().map(|i| tile(*i, s, cx));
    let photos = if s.photos.is_empty() {
        empty_state(icons::IMAGES, "No photos").message("Undo brings them back.").el()
    } else {
        grid(if cx.is_compact() { 150.0 } else { 250.0 }, (22.0, 22.0), photos.collect::<Vec<_>>())
    };
    column((tools(s, cx), photos))
        .gap(16.0)
        .items(Align::Stretch)
        .sheet(s.making, |a: &mut Gallery, _| a.overlays.making = false, || new_album(app))
        .alert(
            s.deleting,
            |a: &mut Gallery, _| a.overlays.deleting = false,
            || {
                dialog(format!("Delete “{}”?", PHOTOS[s.chosen].0))
                    .message("It is removed from all your devices.")
                    .destructive_action("Delete photo", delete)
                    .cancel("Keep")
            },
        )
}

/// What can be done with the photo that is chosen.
fn tools(s: &State, cx: &ViewCx) -> El<Gallery> {
    let sort = |label: &str, by_name: bool, shortcut: &str| {
        menu_item(label).selected(s.by_name == by_name).shortcut(shortcut).on_select(move |a: &mut Gallery, _| {
            a.overlays.by_name = by_name;
            a.overlays.sort();
        })
    };
    let arrange = menu([
        menu_header("Sort by"),
        sort("Date", false, "cmd+1"),
        sort("Name", true, "cmd+2"),
        menu_separator(),
        menu_item("Export").icon(icons::SHARE).submenu(menu([
            menu_item("Copy link").icon(icons::LINK).on_select(|a, _| say(a, "Link copied")),
            menu_item("Send by email").icon(icons::MAIL).on_select(|a, _| say(a, "Sent")),
        ])),
    ]);
    let tool = |icon, name: &'static str, open: fn(&mut State)| {
        icon_button(icon, name).on_press(move |a: &mut Gallery, _| open(&mut a.overlays))
    };
    // Where there is no room for a whole name, an icon stands for it.
    let named = |icon, name: &str, least: f32| if cx.size.w < least { icon_button(icon, name) } else { button(name) };
    let commands = named(icons::SEARCH, "Commands", 600.0);
    let sorting = named(icons::ARROW_UP_DOWN, "Arrange", 370.0);
    let details = tool(icons::INFO, "Details", |s| s.details = true);
    row((
        menu_button(sorting, arrange),
        commands.on_press(|a: &mut Gallery, _| a.finding = true),
        spacer(),
        tool(icons::FOLDER_PLUS, "New album", |s| s.making = true),
        details.popover(s.details, |a: &mut Gallery, _| a.overlays.details = false, || about(s)),
        tool(icons::FOLDER_INPUT, "Move", |s| s.moving = true).action_sheet(
            s.moving,
            |a: &mut Gallery, _| a.overlays.moving = false,
            || {
                let sheet = dialog(format!("Move “{}”", PHOTOS[s.chosen].0)).cancel("Cancel");
                s.albums.iter().enumerate().fold(sheet, |sheet, (i, name)| {
                    sheet.action(format!("To {name}"), move |a: &mut Gallery, _| move_to(a, i))
                })
            },
        ),
        tool(icons::TRASH, "Delete", |s| s.deleting = true).hotkey("delete").disabled(s.photos.is_empty()),
    ))
    .gap(10.0)
    .el()
}

fn about(s: &State) -> Popover<Gallery> {
    let (name, day, art) = PHOTOS[s.chosen];
    let album = s.places.get(&s.chosen).map_or("None", |i| &s.albums[*i]);
    let line = |what: &str, value: &str| setting(what, text(value).secondary()).min_height(0.0);
    popover(
        column((
            art.height(120.0).clip(12.0),
            text(name).headline(),
            column((line("Taken", day), line("Album", album), line("Size", "24 MP"), line("Lens", "35 mm, f/4")))
                .gap(6.0)
                .items(Align::Stretch),
        ))
        .gap(10.0)
        .items(Align::Stretch)
        .width(220.0),
    )
}

fn new_album(app: &Gallery) -> Sheet<Gallery> {
    let create = |a: &mut Gallery, _: &mut Cx| {
        a.overlays.making = false;
        let name = std::mem::take(&mut a.overlays.album);
        let name = if name.is_empty() { "Untitled".into() } else { name };
        say(a, format!("“{name}” created"));
        a.overlays.albums.push(name);
    };
    sheet(
        column((
            text_field(bind!(app.overlays.album)).label("Name").placeholder("Name"),
            toggle("Share with my family", bind!(app.overlays.shared)),
            button("Create album").prominent().on_press(create).fill_width(),
        ))
        .gap(16.0)
        .items(Align::Stretch),
    )
    .title("New album")
}

fn tile(i: usize, s: &State, cx: &ViewCx) -> El<Gallery> {
    let (name, day, art) = PHOTOS[i];
    let favourite = s.favourites.contains(&i);
    let heart = icon(icons::HEART)
        .size(15.0)
        .filled()
        .color(Color::WHITE)
        .padding(8.0)
        .glass_style(cx.theme.with_appearance(Appearance::Dark).glass_clear, Corners::CAPSULE);
    let badge = favourite.then(|| heart.padding(8.0).position_in(Align::End, Align::Start));
    let ring = if i == s.chosen { cx.theme.colors.accent } else { Color::TRANSPARENT };
    let choose = move |a: &mut Gallery, _: &mut Cx| a.overlays.chosen = i;
    let actions = menu([
        menu_item("Favourite").icon(icons::HEART).checked(favourite).on_select(move |a: &mut Gallery, _| {
            if !a.overlays.favourites.remove(&i) {
                a.overlays.favourites.insert(i);
            }
        }),
        menu_item("Copy link").icon(icons::LINK).on_select(|a, _| say(a, "Link copied")),
        menu_separator(),
        menu_item("Delete").icon(icons::TRASH).destructive().shortcut("delete").on_select(move |a: &mut Gallery, _| {
            (a.overlays.chosen, a.overlays.deleting) = (i, true);
        }),
    ]);
    column((
        layers((art, badge))
            .height(if cx.is_compact() { 112.0 } else { 176.0 })
            .clip(14.0)
            .padding(4.0)
            .border(2.0, ring, 18.0)
            // The ring goes around it, so that the pictures line up with the title.
            .padding(-4.0),
        row((text(name).callout().medium().flex(1.0), text(day).footnote().secondary())).padding((2.0, 0.0)),
    ))
    .gap(9.0)
    .items(Align::Stretch)
    .on_tap(choose)
    .context_menu(actions)
    .key(i)
}
