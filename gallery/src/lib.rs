//! Shows every component of the toolkit, and how to build a larger app with it: each
//! page has its own file with its own state.

mod board;
mod controls;
mod glass;
mod indicators;
mod lists;
mod overlays;
mod pickers;
mod settings;
mod styles;
mod text;
mod wallpaper;

use liquid_rust::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Page {
    #[default]
    Glass,
    Controls,
    Text,
    Overlays,
    Lists,
    Pickers,
    Indicators,
    Styles,
    Settings,
}
impl Page {
    pub const ALL: [Page; 9] = [
        Page::Glass,
        Page::Styles,
        Page::Controls,
        Page::Text,
        Page::Overlays,
        Page::Lists,
        Page::Pickers,
        Page::Indicators,
        Page::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Glass => "Glass",
            Page::Controls => "Controls",
            Page::Text => "Text input",
            Page::Overlays => "Menus and dialogs",
            Page::Lists => "Lists and tables",
            Page::Pickers => "Pickers",
            Page::Indicators => "Indicators",
            Page::Styles => "Type, colour, icons",
            Page::Settings => "Appearance",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Page::Glass => icons::DROPLETS,
            Page::Controls => icons::SLIDERS_HORIZONTAL,
            Page::Text => icons::TEXT_CURSOR_INPUT,
            Page::Overlays => icons::LAYERS,
            Page::Lists => icons::LIST,
            Page::Pickers => icons::CALENDAR_DAYS,
            Page::Indicators => icons::CHART_COLUMN,
            Page::Styles => icons::PALETTE,
            Page::Settings => icons::SUN_MOON,
        }
    }
}

pub struct Gallery {
    pub page: Page,
    show_sidebar: bool,
    finding: bool,
    sidebar_width: f32,
    glass: glass::State,
    controls: controls::State,
    text: text::State,
    overlays: overlays::State,
    lists: lists::State,
    board: board::State,
    pickers: pickers::State,
    indicators: indicators::State,
    styles: styles::State,
    settings: Settings,
    sample: settings::Sample,
    pub toasts: Toasts<Gallery>,
}
impl Default for Gallery {
    fn default() -> Self {
        Gallery {
            page: Page::default(),
            show_sidebar: true,
            finding: false,
            sidebar_width: 224.0,
            glass: Default::default(),
            controls: Default::default(),
            text: Default::default(),
            overlays: Default::default(),
            lists: Default::default(),
            board: Default::default(),
            pickers: Default::default(),
            indicators: Default::default(),
            styles: Default::default(),
            settings: Settings::default(),
            sample: Default::default(),
            toasts: Default::default(),
        }
    }
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let compact = cx.is_compact();
    let items = |pages: &[Page]| pages.iter().map(|p| sidebar_item(*p, p.title()).icon(p.icon())).collect::<Vec<_>>();
    let selection = bind!(app.page).and_then(move |app, _| app.show_sidebar &= !compact);
    let pages = sidebar(
        [
            sidebar_section("Material", items(&[Page::Glass, Page::Styles])),
            sidebar_section("Components", items(&Page::ALL[2..8])),
            sidebar_section("App", items(&[Page::Settings])),
        ],
        selection,
    );
    let content = match app.page {
        Page::Glass => glass::view(app, cx),
        Page::Controls => page(app, cx, controls::view(app, cx)),
        Page::Text => page(app, cx, text::view(app, cx)),
        Page::Overlays => page(app, cx, overlays::view(app, cx)),
        Page::Lists => lists::view(app, cx),
        Page::Pickers => page(app, cx, pickers::view(app, cx)),
        Page::Indicators => page(app, cx, indicators::view(app, cx)),
        Page::Styles => page(app, cx, styles::view(app, cx)),
        Page::Settings => page(app, cx, settings::view(app, cx)),
    };
    let behind = if app.page == Page::Glass { glass::behind(app) } else { ().el() };
    let split = split_view(pages, content.key(app.page))
        .behind(behind)
        .shown(bind!(app.show_sidebar))
        .width(bind!(app.sidebar_width))
        .full_bleed()
        .window_bar();
    let with_toasts = layers((split, toasts(&app.toasts, |app: &mut Gallery| &mut app.toasts)));
    window_frame(with_toasts).command_palette(bind!(app.finding), command_palette(commands(app)))
}

/// Everything that Cmd+K, or Ctrl+K, finds.
fn commands(app: &Gallery) -> [(&'static str, Menu<Gallery>); 2] {
    let pages = Page::ALL.map(|p| {
        let open = move |app: &mut Gallery, _: &mut Cx| app.page = p;
        menu_item(p.title()).icon(p.icon()).on_select(open)
    });
    let sidebar = menu_item("Sidebar").checked(app.show_sidebar).shortcut("cmd+b");
    let sidebar = sidebar.on_select(|app: &mut Gallery, _| app.show_sidebar = !app.show_sidebar);
    let looks = menu_item("Theme").icon(icons::SUN_MOON).submenu(settings::commands(app));
    [("Go to", menu(pages)), ("View", menu([sidebar, looks]))]
}

/// The bar at the top of every page. Without a sidebar it has a button to bring it back.
fn bar(app: &Gallery, cx: &ViewCx) -> Toolbar<Gallery> {
    let bar = toolbar(app.page.title()).window_bar();
    if app.show_sidebar && !cx.is_compact() {
        return bar;
    }
    bar.leading(icon_button(icons::PANEL_LEFT, "Show sidebar").on_press(|app: &mut Gallery, _| app.show_sidebar = true))
}

fn page(app: &Gallery, cx: &ViewCx, content: impl View<Gallery>) -> El<Gallery> {
    scroll_page(bar(app, cx), content).margin(24.0).el()
}

/// A titled card, the building block of most pages.
fn card(title: &str, cx: &ViewCx, content: impl View<Gallery>) -> El<Gallery> {
    column((text(title).headline().as_heading(), content))
        .gap(14.0)
        .items(Align::Stretch)
        .padding(18.0)
        .background(cx.theme.colors.surface, 22.0)
}

/// Cards in as many columns as fit.
fn cards(cards: Vec<El<Gallery>>) -> El<Gallery> {
    masonry(340.0, 16.0, cards)
}

/// A label with a control at the end of the line.
fn setting(label: &str, control: impl View<Gallery>) -> El<Gallery> {
    // In a narrow window whichever is wider gives way, and no word is cut in two.
    row((text(label), control)).gap(12.0).justify(Justify::SpaceBetween).min_height(30.0).el()
}
