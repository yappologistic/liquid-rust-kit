//! Shows every component of the toolkit, and how to build a larger app with it: each
//! page has its own file with its own state.

mod controls;
mod glass;
mod overlays;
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
    Styles,
    Settings,
}
impl Page {
    pub const ALL: [Page; 6] = [Page::Glass, Page::Controls, Page::Text, Page::Overlays, Page::Styles, Page::Settings];

    pub fn title(self) -> &'static str {
        match self {
            Page::Glass => "Glass",
            Page::Controls => "Controls",
            Page::Text => "Text input",
            Page::Overlays => "Menus and dialogs",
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
            Page::Styles => icons::PALETTE,
            Page::Settings => icons::SUN_MOON,
        }
    }
}

pub struct Gallery {
    pub page: Page,
    show_sidebar: bool,
    sidebar_width: f32,
    glass: glass::State,
    controls: controls::State,
    text: text::State,
    overlays: overlays::State,
    styles: styles::State,
    settings: Settings,
    pub toasts: Toasts<Gallery>,
}
impl Default for Gallery {
    fn default() -> Self {
        Gallery {
            page: Page::default(),
            show_sidebar: true,
            sidebar_width: 224.0,
            glass: Default::default(),
            controls: Default::default(),
            text: Default::default(),
            overlays: Default::default(),
            styles: Default::default(),
            settings: Settings::default(),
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
            sidebar_section("Components", items(&[Page::Controls, Page::Text, Page::Overlays])),
            sidebar_section("App", items(&[Page::Settings])),
        ],
        selection,
    );
    let content = match app.page {
        Page::Glass => glass::view(app, cx),
        Page::Controls => page(app, controls::view(app, cx)),
        Page::Text => page(app, text::view(app, cx)),
        Page::Overlays => page(app, overlays::view(app, cx)),
        Page::Styles => page(app, styles::view(app, cx)),
        Page::Settings => page(app, settings::view(app, cx)),
    };
    let split = split_view(pages, content.key(app.page))
        .shown(bind!(app.show_sidebar))
        .width(bind!(app.sidebar_width))
        .full_bleed()
        .window_bar();
    let with_toasts = layers((split, toasts(&app.toasts, |app: &mut Gallery| &mut app.toasts)));
    window_frame(with_toasts).shortcut("cmd+b", |app: &mut Gallery, _| app.show_sidebar = !app.show_sidebar)
}

fn page(app: &Gallery, content: impl View<Gallery>) -> El<Gallery> {
    scroll_page(toolbar(app.page.title()), content).margin(24.0).el()
}

/// A titled card, the building block of most pages.
fn card(title: &str, cx: &ViewCx, content: impl View<Gallery>) -> El<Gallery> {
    column((text(title).headline(), content))
        .gap(14.0)
        .items(Align::Stretch)
        .padding(18.0)
        .background(cx.theme.colors.surface, 22.0)
}

/// Cards in as many columns as fit.
fn cards(cards: Vec<El<Gallery>>) -> El<Gallery> {
    grid(300.0, 16.0, cards)
}

/// A label with a control at the end of the line.
fn setting(label: &str, control: impl View<Gallery>) -> El<Gallery> {
    row((text(label).flex(1.0), control)).gap(12.0).min_height(30.0)
}
