//! Everything that floats: menus, a picker, sheets, alerts, popovers, tooltips and
//! toasts, in a small wallpaper collection.
//!
//! `cargo run -p liquid-rust --example overlays`

use liquid_rust::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Newest,
    Name,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Album {
    Everything,
    Work,
    Holidays,
}

#[derive(Clone)]
pub struct Paper {
    pub id: u32,
    pub name: String,
    pub colors: [Color; 2],
    pub album: Album,
    pub favorite: bool,
}

/// What is open is part of the state, like everything else.
pub struct State {
    pub papers: Vec<Paper>,
    pub sort: Sort,
    pub names: bool,
    pub album: Album,
    pub creating: bool,
    pub palette: usize,
    pub showing_info: bool,
    pub exporting: bool,
    /// The wallpaper the user is asked about.
    pub deleting: Option<u32>,
    pub toasts: Toasts<State>,
}

const PALETTES: [(&str, [Color; 2]); 6] = [
    ("Coral", [Color::hex(0xFF7A59), Color::hex(0xFFC46B)]),
    ("Lagoon", [Color::hex(0x1FA2FF), Color::hex(0x6EF0C5)]),
    ("Orchid", [Color::hex(0x7B5CFF), Color::hex(0xF58CD8)]),
    ("Meadow", [Color::hex(0x2FB170), Color::hex(0xD3EE7C)]),
    ("Dusk", [Color::hex(0x2B2F77), Color::hex(0xE86A92)]),
    ("Sand", [Color::hex(0xC79A6B), Color::hex(0xF4E3C1)]),
];

impl Default for State {
    fn default() -> Self {
        let paper = |i: usize| Paper {
            id: i as u32,
            name: PALETTES[i].0.into(),
            colors: PALETTES[i].1,
            album: Album::Everything,
            favorite: i == 1,
        };
        State {
            papers: (0..PALETTES.len()).map(paper).collect(),
            sort: Sort::Newest,
            names: true,
            album: Album::Everything,
            creating: false,
            palette: 0,
            showing_info: false,
            exporting: false,
            deleting: None,
            toasts: Toasts::default(),
        }
    }
}

impl State {
    fn add(&mut self, colors: [Color; 2], name: String) {
        let id = self.papers.iter().map(|p| p.id + 1).max().unwrap_or(0);
        self.toasts.push(toast(format!("Added {name}")).kind(ToastKind::Success));
        self.papers.push(Paper { id, name, colors, album: self.album, favorite: false });
    }
    fn duplicate(&mut self, id: u32) {
        if let Some(p) = self.papers.iter().find(|p| p.id == id).cloned() {
            self.add(p.colors, format!("{} copy", p.name));
        }
    }
    fn delete(&mut self, id: u32) {
        let Some(i) = self.papers.iter().position(|p| p.id == id) else { return };
        let gone = self.papers.remove(i);
        let message = toast(format!("{} deleted", gone.name)).icon(icons::TRASH);
        self.toasts.push(message.action("Undo", move |app: &mut State, _| app.papers.insert(i, gone.clone())));
    }
    fn change(&mut self, id: u32, f: impl FnOnce(&mut Paper)) {
        if let Some(p) = self.papers.iter_mut().find(|p| p.id == id) {
            f(p);
        }
    }
}

pub fn view(app: &State, cx: &ViewCx) -> El<State> {
    let mut papers: Vec<&Paper> =
        app.papers.iter().filter(|p| app.album == Album::Everything || p.album == app.album).collect();
    match app.sort {
        Sort::Newest => papers.sort_by_key(|p| std::cmp::Reverse(p.id)),
        Sort::Name => papers.sort_by(|a, b| a.name.cmp(&b.name)),
    }
    let cards: Vec<_> = papers.into_iter().map(|p| card(app, p, cx).key(p.id)).collect();
    let page = column((
        menus(app).padding((12.0, 6.0)),
        toolbar(app, cx).padding((20.0, 8.0)),
        scroll(grid(if cx.is_compact() { 150.0 } else { 240.0 }, 16.0, cards))
            .content_inset((6.0, 20.0, 40.0, 20.0))
            .flex(1.0),
    ))
    .gap(0.0)
    .items(Align::Stretch);

    // Sheets and alerts can be attached to any view. The page is a good place for
    // those that do not belong to a particular control.
    let page = page
        .sheet(
            app.creating,
            |app: &mut State, _| app.creating = false,
            || sheet(new_wallpaper(app)).title("New wallpaper").width(400.0),
        )
        .alert_for(
            app.papers.iter().find(|p| Some(p.id) == app.deleting),
            |app: &mut State, _| app.deleting = None,
            |p| {
                let id = p.id;
                dialog(format!("Delete “{}”?", p.name))
                    .message("It will be removed from all your devices.")
                    .destructive_action("Delete", move |app: &mut State, _| app.delete(id))
                    .cancel("Keep it")
            },
        );
    layers((page, toasts(&app.toasts, |app: &mut State| &mut app.toasts)))
}

/// Shortcuts written next to an item work by themselves.
fn menus(app: &State) -> El<State> {
    menu_bar([
        (
            "File",
            menu([
                menu_item("New wallpaper…")
                    .icon(icons::PLUS)
                    .shortcut("cmd+n")
                    .on_select(|app: &mut State, _| app.creating = true),
                menu_item("Export…")
                    .icon(icons::SHARE)
                    .shortcut("cmd+e")
                    .on_select(|app: &mut State, _| app.exporting = true),
                menu_separator(),
                menu_item("Close window").icon(icons::X).shortcut("cmd+w").on_select(|_, cx| cx.close_window()),
            ]),
        ),
        (
            "View",
            menu([
                menu_item("Show names")
                    .checked(app.names)
                    .shortcut("cmd+l")
                    .on_select(|app: &mut State, _| app.names = !app.names),
                menu_separator(),
                menu_header("Sort by"),
                menu_item("Newest first")
                    .selected(app.sort == Sort::Newest)
                    .on_select(|app: &mut State, _| app.sort = Sort::Newest),
                menu_item("Name")
                    .selected(app.sort == Sort::Name)
                    .on_select(|app: &mut State, _| app.sort = Sort::Name),
                menu_separator(),
                menu_item("Appearance").submenu(menu([
                    menu_item("Match system").on_select(|_, cx| cx.set_appearance(None)),
                    menu_item("Light").on_select(|_, cx| cx.set_appearance(Some(Appearance::Light))),
                    menu_item("Dark").on_select(|_, cx| cx.set_appearance(Some(Appearance::Dark))),
                ])),
            ]),
        ),
    ])
    .el()
}

fn toolbar(app: &State, cx: &ViewCx) -> El<State> {
    let albums = [
        (Album::Everything, icons::IMAGES, "Everything"),
        (Album::Work, icons::BRIEFCASE, "Work"),
        (Album::Holidays, icons::TREE_PALM, "Holidays"),
    ];
    let title = if cx.is_compact() { text("Papers").title2() } else { text("Wallpapers").title() }.as_heading();
    let export = icon_button(icons::SHARE, "Export").on_press(|app: &mut State, _| app.exporting = true);
    row((
        title.single_line(),
        spacer(),
        picker(albums, bind!(app.album)).label("Album"),
        export.tooltip("Export the collection").action_sheet(
            app.exporting,
            |app: &mut State, _| app.exporting = false,
            || {
                let done = |what: &'static str| {
                    move |app: &mut State, _: &mut Cx| {
                        app.toasts.push(toast(format!("Exported as {what}")).kind(ToastKind::Success));
                    }
                };
                dialog("Export collection")
                    .message("Choose a format for all wallpapers.")
                    .default_action("Images", done("images"))
                    .action("Archive", done("an archive"))
                    .cancel("Cancel")
            },
        ),
        icon_button(icons::INFO, "About")
            .on_press(|app: &mut State, _| app.showing_info = !app.showing_info)
            .tooltip("About this collection")
            .popover(
                app.showing_info,
                |app: &mut State, _| app.showing_info = false,
                || {
                    let favorites = app.papers.iter().filter(|p| p.favorite).count();
                    popover(
                        column((
                            text("Your collection").headline(),
                            text(format!("Wallpapers: {}, favourites: {favorites}", app.papers.len()))
                                .callout()
                                .secondary(),
                        ))
                        .gap(3.0),
                    )
                },
            ),
        icon_button(icons::PLUS, "New")
            .prominent()
            .on_press(|app: &mut State, _| app.creating = true)
            .tooltip("New wallpaper"),
    ))
    .gap(10.0)
    .el()
}

fn card(app: &State, p: &Paper, cx: &ViewCx) -> El<State> {
    let height = if cx.is_compact() { 116.0 } else { 164.0 };
    let id = p.id;
    let art = Gradient::diagonal(&p.colors);
    let heart = p.favorite.then(|| icon(icons::HEART).filled().size(16.0).color(Color::WHITE).padding(12.0));
    let art = View::<State>::height((), height).background(art, 18.0);
    let art = layers((art.fill_width(), heart.position_in(Align::End, Align::Start).max_height(height)));
    let name = app.names.then(|| text(p.name.clone()).medium().single_line().padding((4.0, 0.0)));
    let into = |album: Album, label: &str| {
        menu_item(label)
            .selected(p.album == album)
            .on_select(move |app: &mut State, _| app.change(id, |p| p.album = album))
    };
    column((art, name)).gap(7.0).items(Align::Stretch).access_label(p.name.clone()).context_menu(menu([
        menu_item(if p.favorite { "Remove from favourites" } else { "Add to favourites" })
            .icon(icons::HEART)
            .on_select(move |app: &mut State, _| app.change(id, |p| p.favorite = !p.favorite)),
        menu_item("Duplicate").icon(icons::COPY).on_select(move |app: &mut State, _| app.duplicate(id)),
        menu_item("Move to")
            .icon(icons::FOLDER)
            .submenu(menu([into(Album::Work, "Work"), into(Album::Holidays, "Holidays")])),
        menu_separator(),
        menu_item("Delete…")
            .icon(icons::TRASH)
            .destructive()
            .on_select(move |app: &mut State, _| app.deleting = Some(id)),
    ]))
}

fn new_wallpaper(app: &State) -> El<State> {
    let (_, colors) = PALETTES[app.palette];
    let names = PALETTES.iter().enumerate().map(|(i, (name, _))| (i, *name));
    column((
        View::<State>::height((), 150.0).fill_width().background(Gradient::diagonal(&colors), 18.0),
        row((text("Colours"), spacer(), picker(names, bind!(app.palette)).label("Colours"))),
        row((
            spacer(),
            button("Create").prominent().on_press(|app: &mut State, _| {
                let (name, colors) = PALETTES[app.palette];
                app.add(colors, name.into());
                app.creating = false;
            }),
        )),
    ))
    .gap(16.0)
    .items(Align::Stretch)
    .el()
}

fn main() -> Result<(), AppError> {
    App::new(State::default(), view).title("Wallpapers").size(860.0, 620.0).min_size(320.0, 320.0).run()
}
