//! A trail guide that adapts from a desktop window to the width of a phone: a sidebar
//! and an inspector when there is room, tabs and drawers when there is not.
//!
//! `cargo run -p liquid-rust --example navigation`

use liquid_rust::*;

#[derive(Clone, Copy, PartialEq, Hash)]
pub enum Section {
    All,
    Saved,
    Walked,
    Region(&'static str),
}
impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::All => "Trails",
            Section::Saved => "Saved",
            Section::Walked => "Walked",
            Section::Region(name) => name,
        }
    }
}

/// A page on top of the list of trails. The numbers are positions in `Guide::trails`.
#[derive(Clone, Hash)]
pub enum Page {
    Trail(usize),
    Stages(usize),
}

pub struct Trail {
    name: &'static str,
    region: &'static str,
    km: f32,
    climb: u32,
    hours: f32,
    colors: [u32; 3],
    saved: bool,
    walked: bool,
}

pub struct Guide {
    pub section: Section,
    pub path: Vec<Page>,
    pub show_sidebar: bool,
    pub sidebar_width: f32,
    pub show_info: bool,
    pub trails: Vec<Trail>,
}

const REGIONS: [&str; 3] = ["Northern Fells", "Lake Country", "Salt Coast"];

impl Default for Guide {
    fn default() -> Self {
        let trail = |name, region: usize, km, climb, hours, colors, saved, walked| Trail {
            name,
            region: REGIONS[region],
            km,
            climb,
            hours,
            colors,
            saved,
            walked,
        };
        Guide {
            section: Section::All,
            path: Vec::new(),
            show_sidebar: true,
            sidebar_width: 230.0,
            show_info: false,
            trails: vec![
                trail("Heron Ridge", 1, 12.4, 640, 4.5, [0x2E7D6B, 0x8CCB9B, 0xF6D28B], true, false),
                trail("The Slate Stair", 0, 8.1, 910, 4.0, [0x2B3A67, 0x7C83C8, 0xF2A7A0], false, true),
                trail("Lantern Bay", 2, 15.0, 220, 4.8, [0x0E6BA8, 0x5EC4D8, 0xFBE3B5], true, true),
                trail("Birch Hollow Loop", 1, 5.6, 140, 1.8, [0x4C7A34, 0xB8D26A, 0xF7F1C1], false, true),
                trail("Old Signal Path", 0, 18.7, 1240, 7.5, [0x5B2A52, 0xC0587E, 0xFFC27A], true, false),
                trail("Gull Point", 2, 7.3, 90, 2.1, [0x37667E, 0x9CC4CC, 0xF3E9DC], false, false),
                trail("Three Tarns", 1, 14.2, 720, 5.2, [0x1F4E79, 0x4FA3A5, 0xC8E6A0], false, false),
                trail("Kestrel Edge", 0, 10.9, 830, 4.6, [0x6A4C2F, 0xD08C4A, 0xF8D9A0], true, false),
                trail("Saltmarsh Way", 2, 11.8, 40, 3.0, [0x6B7F3A, 0xC2B86B, 0xF4E7C5], false, false),
            ],
        }
    }
}
impl Guide {
    fn count(&self, section: Section) -> usize {
        self.trails.iter().filter(|t| t.is_in(section)).count()
    }
}
impl Trail {
    fn is_in(&self, section: Section) -> bool {
        match section {
            Section::All => true,
            Section::Saved => self.saved,
            Section::Walked => self.walked,
            Section::Region(r) => self.region == r,
        }
    }
    fn art(&self) -> Hills {
        Hills(self.colors.map(Color::hex))
    }
}

/// Hills in front of a low sun, in colours from near to far.
struct Hills([Color; 3]);
impl_view!(Hills);

impl<S: 'static> Widget<S> for Hills {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.biggest_or(size(300.0, 200.0))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let (r, [near, middle, far]) = (cx.bounds(), self.0);
        cx.scene.push_clip(r, 0.0);
        cx.scene.fill(r, 0.0, Gradient::vertical(&[middle.mix(far, 0.45), far]));
        let sun = Rect::from_center_size(pt(r.x + r.w * 0.72, r.y + r.h * 0.46), Size::square(r.h * 0.34));
        cx.scene.fill(sun, Corners::CAPSULE, far.lighten(0.5));
        for (x, y, width, color) in [
            (0.16, 0.50, 0.9, middle.mix(far, 0.35)),
            (0.92, 0.58, 1.0, middle),
            (0.40, 0.72, 1.2, middle.mix(near, 0.6)),
            (1.05, 0.84, 0.9, near),
        ] {
            let hill = rect(r.x + r.w * (x - width / 2.0), r.y + r.h * y, r.w * width, r.w * width * 0.5);
            cx.scene.fill(hill, Corners::CAPSULE, Gradient::vertical(&[color, color.mix(near, 0.5)]));
        }
        cx.scene.pop_clip();
    }
}

pub fn view(app: &Guide, cx: &ViewCx) -> El<Guide> {
    let compact = cx.is_compact();
    let section = bind!(app.section).and_then(move |app, _| {
        // Another section starts at its list again.
        app.path.clear();
        // The sidebar is a drawer in narrow windows and has done its job now.
        app.show_sidebar &= !compact;
    });

    let content = if compact {
        let tabs = [
            tab(Section::All, icons::MAP, "Trails"),
            tab(Section::Saved, icons::HEART, "Saved"),
            tab(Section::Walked, icons::FOOTPRINTS, "Walked"),
        ];
        tab_view(tabs, section.clone(), pages(app, cx))
            .action(icons::DICES, "Surprise me", surprise)
            .folds_on_scroll()
            .el()
    } else {
        pages(app, cx)
    };
    let split = split_view(places(app, section), content)
        .shown(bind!(app.show_sidebar))
        .width(bind!(app.sidebar_width))
        .inspector(packing_list(app), bind!(app.show_info))
        .full_bleed()
        .window_bar();
    window_frame(split).shortcut("cmd+b", |app: &mut Guide, _| app.show_sidebar = !app.show_sidebar)
}

fn surprise(app: &mut Guide, _: &mut Cx) {
    let next = match app.path.first() {
        Some(Page::Trail(i) | Page::Stages(i)) => (i + 4) % app.trails.len(),
        None => 4,
    };
    app.path = vec![Page::Trail(next)];
}

fn places(app: &Guide, section: Binding<Guide, Section>) -> El<Guide> {
    let item = |s: Section, icon| sidebar_item(s, s.title()).icon(icon).badge(app.count(s));
    sidebar(
        [
            sidebar_section(
                "Library",
                [
                    item(Section::All, icons::MAP),
                    item(Section::Saved, icons::HEART),
                    item(Section::Walked, icons::FOOTPRINTS),
                ],
            ),
            sidebar_section("Regions", REGIONS.map(|r| item(Section::Region(r), icons::MOUNTAIN))),
        ],
        section,
    )
    .el()
}

fn pages(app: &Guide, cx: &ViewCx) -> El<Guide> {
    let bar = toolbar(app.section.title()).window_bar().leading(
        icon_button(icons::PANEL_LEFT, "Toggle sidebar")
            .on_press(|app: &mut Guide, _| app.show_sidebar = !app.show_sidebar),
    );
    // Every section has a stack of its own.
    navigation_stack(bind!(app.path), scroll_page(bar, trail_list(app, cx)), |page| match page {
        Page::Trail(i) => trail_page(app, *i, cx),
        Page::Stages(i) => stages_page(&app.trails[*i]),
    })
    .key(app.section)
}

fn trail_list(app: &Guide, cx: &ViewCx) -> El<Guide> {
    let trails = app.trails.iter().enumerate().filter(|(_, t)| t.is_in(app.section));
    let cards: Vec<_> = trails.map(|(i, t)| trail_card(i, t, cx)).collect();
    if cards.is_empty() {
        let tip = "Tap the heart on the page of a trail to keep it.";
        return empty_state(icons::MOUNTAIN, "No trails here yet").message(tip).el();
    }
    grid(250.0, 14.0, cards)
}

fn distance(km: f32) -> String {
    format!("{} km", Locale::shared().number(km.into(), 1))
}
fn height(m: u32) -> String {
    format!("{} m", Locale::shared().number(m.into(), 0))
}
fn trail_card(i: usize, t: &Trail, cx: &ViewCx) -> El<Guide> {
    let facts = format!("{}  ·  {} up", distance(t.km), height(t.climb));
    let heart = t.saved.then(|| icon(icons::HEART).size(16.0).filled().color(Color::WHITE).padding(12.0));
    column((
        layers((t.art(), heart.position_in(Align::End, Align::Start)))
            .height(112.0)
            .decor(Decor::new(Corners::top(18.0)).clip()),
        column((text(t.name).headline(), text(facts).footnote().secondary())).gap(2.0).padding((14.0, 11.0)),
    ))
    .gap(0.0)
    .items(Align::Stretch)
    .decor(Decor::new(18.0).fill(cx.theme.colors.surface).shadow(Shadow::SOFT))
    .on_tap(move |app: &mut Guide, _| app.path.push(Page::Trail(i)))
}

fn trail_page(app: &Guide, i: usize, cx: &ViewCx) -> PageView<Guide> {
    let t = &app.trails[i];
    let bar = toolbar(t.name).window_bar().trailing(toolbar_group((
        toolbar_button(icons::HEART, if t.saved { "Remove from saved" } else { "Save" })
            .on_press(move |app: &mut Guide, _| app.trails[i].saved = !app.trails[i].saved),
        toolbar_button(icons::BACKPACK, "Packing list").on_press(|app: &mut Guide, _| app.show_info = !app.show_info),
    )));
    let stat = |icon_: Icon, value: String, name: &'static str| {
        column((icon(icon_).size(18.0).secondary(), text(value).title2().tabular(), text(name).footnote().secondary()))
            .gap(4.0)
            .flex(1.0)
    };
    let start = "The path leaves the car park by the stone bridge and climbs gently through birches. \
        After the second gate the trees end and the whole valley opens up below.";
    let middle = "Take the left fork at the cairn, since the right one is boggy for most of the year. \
        The last kilometre follows an old wall, and in clear weather you can see the sea.";
    let end = "The way back is the same as far as the cairn. From there a grassy track leads down to the \
        river, which is lovely in the evening light.";
    let body = column((
        t.art().height(if cx.is_compact() { 190.0 } else { 260.0 }).clip(22.0),
        row((
            stat(icons::ROUTE, distance(t.km), "Distance"),
            stat(icons::MOUNTAIN, height(t.climb), "Climb"),
            stat(icons::CLOCK, format!("{} h", t.hours), "Time"),
        )),
        text(start),
        text(middle),
        button("Show stages")
            .icon(icons::LIST_ORDERED)
            .prominent()
            .on_press(move |app: &mut Guide, _| app.path.push(Page::Stages(i)))
            .align(Align::Start),
        text(end).secondary(),
    ))
    .gap(18.0)
    .items(Align::Stretch);
    scroll_page(bar, body)
}

fn packing_list(app: &Guide) -> El<Guide> {
    let climb = match app.path.first() {
        Some(Page::Trail(i) | Page::Stages(i)) => app.trails[*i].climb,
        None => 0,
    };
    let mut things = vec![(icons::DROPLET, "Water"), (icons::MAP, "Map"), (icons::CLOUD_RAIN, "Rain jacket")];
    if climb > 700 {
        things.extend([(icons::FLASHLIGHT, "Torch"), (icons::THERMOMETER_SNOWFLAKE, "Warm layer")]);
    }
    let rows = things.into_iter().map(|(i, name)| row((icon(i).secondary(), text(name))).gap(12.0).el());
    let list = column(rows.collect::<Vec<_>>()).gap(16.0);
    scroll(column((text("Packing list").title2(), list)).gap(18.0)).content_inset((18.0, 20.0)).el()
}

fn stages_page(t: &Trail) -> PageView<Guide> {
    let names = ["Stone bridge", "Second gate", "Cairn", "Old wall", "Viewpoint", "Back at the bridge"];
    let stage = |(i, name): (usize, &str)| {
        row((
            text((i + 1).to_string()).headline().tabular().secondary().width(24.0),
            text(name),
            spacer(),
            text(distance(t.km * (i as f32 + 1.0) / names.len() as f32)).secondary().tabular(),
        ))
        .padding((0.0, 13.0))
    };
    let rows: Vec<_> = names.iter().copied().enumerate().map(stage).collect();
    scroll_page(toolbar("Stages").window_bar(), column(rows).gap(0.0).items(Align::Stretch))
}

#[allow(dead_code)]
fn main() -> Result<(), AppError> {
    App::new(Guide::default(), view)
        .title("Trail Guide")
        .size(980.0, 680.0)
        .integrated_title_bar()
        .backdrop(Backdrop::Transparent)
        .run()
}
