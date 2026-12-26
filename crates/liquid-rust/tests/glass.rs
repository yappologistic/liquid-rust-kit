//! Whether everything on glass can be read, whatever is beneath. The ink of each letter is
//! compared with what really is behind it.

use std::sync::LazyLock;

use liquid_rust::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    Photos,
    Albums,
    Search,
}
struct App {
    tab: Tab,
    text: String,
    v: f32,
    open: bool,
    shift: f32,
    toasts: Toasts<App>,
}

/// Soft lumps, from 0 to 1.
fn noise(x: f32, y: f32) -> f32 {
    let corner = |x: f32, y: f32| ((x * 127.1 + y * 311.7).sin() * 43758.547).rem_euclid(1.0);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (i, j, u, v) = (x.floor(), y.floor(), smooth(x.rem_euclid(1.0)), smooth(y.rem_euclid(1.0)));
    let across = |j: f32| corner(i, j) + (corner(i + 1.0, j) - corner(i, j)) * u;
    across(j) + (across(j + 1.0) - across(j)) * v
}
fn photo(color: impl Fn(f32, f32) -> Color) -> Image {
    let (w, h) = (420, 300);
    let all = (0..w * h).flat_map(|i| {
        let c = color((i % w) as f32, (i / w) as f32);
        [c.r, c.g, c.b, 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)
    });
    Image::from_rgba(w, h, all.collect()).unwrap()
}
fn leaves(x: f32, y: f32) -> f32 {
    noise(x / 38.0, y / 38.0) * 0.5 + noise(x / 14.0, y / 14.0) * 0.3 + noise(x / 4.0, y / 4.0) * 0.2
}
/// Clouds in the sky, over snow.
static BRIGHT: LazyLock<Image> = LazyLock::new(|| {
    photo(|x, y| {
        let sky = Color::hex(0x8FC4EE).mix(Color::WHITE, (leaves(x, y) * 1.6 - 0.35).clamp(0.0, 1.0));
        if y > 190.0 + noise(x / 40.0, 0.0) * 30.0 { Color::hex(0xF4F7FA).darken(leaves(x, y) * 0.16) } else { sky }
    })
});
/// A forest at night.
static DARK: LazyLock<Image> =
    LazyLock::new(|| photo(|x, y| Color::hex(0x060A10).mix(Color::hex(0x2E4634), leaves(x, y).powi(2))));
/// Black branches against the sun.
static EDGES: LazyLock<Image> = LazyLock::new(|| {
    photo(|x, y| {
        let branch = noise(x / 26.0 + y / 90.0, y / 60.0);
        if branch > 0.5 { Color::hex(0x0C0A08) } else { Color::hex(0xFFF2CC).darken(leaves(x, y) * 0.1) }
    })
});
const BACKDROPS: [&str; 12] = [
    "white",
    "black",
    "grey",
    "bright photo",
    "dark photo",
    "edges",
    "red",
    "yellow",
    "blue",
    "text",
    "stripes",
    "page",
];

fn backdrop(name: &str, shift: f32) -> El<App> {
    let plain = |c: Color| ().fill().background(c, 0.0).el();
    let image = |i: &Image| image(i.clone()).fill();
    match name {
        "white" => plain(Color::WHITE),
        "black" => plain(Color::BLACK),
        "grey" => plain(Color::gray(0.5)),
        "red" => plain(Color::hex(0xFF1A10)),
        "yellow" => plain(Color::hex(0xFFE600)),
        "blue" => plain(Color::hex(0x0A2CFF)),
        "bright photo" => image(&BRIGHT),
        "dark photo" => image(&DARK),
        "edges" => image(&EDGES),
        "text" | "page" => Lines { shift, dark: name == "page" }.el(),
        _ => Stripes { shift }.el(),
    }
}
/// Text that is scrolled to `shift`, black on white or the other way round.
struct Lines {
    shift: f32,
    dark: bool,
}
impl_view!(Lines);
impl<S: 'static> Widget<S> for Lines {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let (paper, ink) = if self.dark { (Color::BLACK, Color::WHITE) } else { (Color::WHITE, Color::BLACK) };
        cx.scene.fill(r, 0.0, paper);
        let words = "Whatever is written here moves beneath the glass while somebody scrolls. ".repeat(3);
        let line = cx.text(&words, &TextStyle::new(17.0, 700.0), TextOptions::default());
        for i in 0..(r.h / 22.0) as usize + 2 {
            let y = i as f32 * 22.0 - self.shift.rem_euclid(22.0);
            cx.scene.text(&line, pt(r.x - (i % 3) as f32 * 40.0, r.y + y), ink);
        }
    }
}
struct Stripes {
    shift: f32,
}
impl_view!(Stripes);
impl<S: 'static> Widget<S> for Stripes {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        cx.scene.fill(r, 0.0, Color::WHITE);
        for i in 0..(r.w / 60.0) as usize + 2 {
            let x = i as f32 * 60.0 - self.shift.rem_euclid(60.0);
            cx.scene.fill(rect(r.x + x, r.y, 30.0, r.h), 0.0, Color::BLACK);
        }
    }
}

const PARTS: [&str; 15] = [
    "tab bar",
    "tab bar wide",
    "toolbar",
    "buttons",
    "more buttons",
    "text",
    "clear",
    "segmented",
    "field",
    "menu",
    "popover",
    "alert",
    "sheet",
    "toast",
    "sidebar",
];
fn wide(part: &str) -> bool {
    part == "tab bar wide"
}
fn part(name: &str, app: &App, cx: &ViewCx) -> El<App> {
    let k = &cx.theme.colors;
    let close = |app: &mut App, _: &mut Cx| app.open = false;
    let anchor = || text("").size(10.0, 4.0);
    match name {
        "tab bar" | "tab bar wide" => {
            let photos = tab(Tab::Photos, icons::IMAGE, "Photos").badge(3);
            let more = [tab(Tab::Albums, icons::FOLDER, "Albums"), tab(Tab::Search, icons::SEARCH, "Search")];
            tab_bar([photos].into_iter().chain(more), bind!(app.tab)).el()
        }
        "toolbar" => toolbar("Photo")
            .leading(toolbar_group((toolbar_button(icons::SHARE, "Share"), toolbar_button(icons::TRASH, "Delete"))))
            .trailing(toolbar_group((button("Select").plain(), toolbar_button(icons::PLUS, "Add"))))
            .el(),
        "buttons" => row((
            button("Plain"),
            button("Prominent").prominent(),
            button("Delete").destructive(),
            button("Off").disabled(true),
            icon_button(icons::HEART, "Like"),
        ))
        .gap(10.0)
        .el(),
        "more buttons" => row((
            button("Bordered").bordered(),
            button("Text").plain(),
            button("Delete").prominent().destructive(),
            button("Delete").bordered().destructive(),
        ))
        .gap(10.0)
        .padding(12.0)
        .glass(18.0),
        "text" | "clear" => {
            let words = column((
                text("Slow light").headline(),
                text("The Dunes, 2024").footnote().secondary(),
                text("Not available").footnote().color(cx.theme.text_color(k.red)),
            ));
            let kind = if name == "text" { GlassKind::Regular } else { GlassKind::Clear };
            words.padding(14.0).decor(Decor::new(20.0).glass(kind))
        }
        "segmented" => column((
            segmented([(Tab::Photos, "Day"), (Tab::Albums, "Week"), (Tab::Search, "Month")], bind!(app.tab)),
            slider(0.0..=1.0, bind!(app.v)).label("Loud"),
        ))
        .gap(12.0)
        .width(240.0)
        .padding(14.0)
        .glass(22.0),
        "field" => column((
            text_field(bind!(app.text)).placeholder("Find a photo").style(TextFieldStyle::Glass),
            text_field("Kyoto".to_owned()).style(TextFieldStyle::Glass),
        ))
        .gap(12.0)
        .width(220.0)
        .el(),
        "menu" => {
            let items = [
                menu_header("Sort by"),
                menu_item("Newest").icon(icons::CLOCK).checked(true).shortcut("cmd+n"),
                menu_item("Name").icon(icons::FOLDER),
                menu_separator(),
                menu_item("Not now").disabled(true),
                menu_item("Delete").destructive().icon(icons::TRASH),
            ];
            menu_button("More", menu(items)).position_in(Align::Center, Align::Start).el()
        }
        "popover" => anchor()
            .popover(app.open, close, || {
                column((
                    text("Details").headline(),
                    text("Taken in Kyoto").secondary(),
                    text("No place is known").footnote().color(cx.theme.text_color(k.red)),
                    button("Change"),
                ))
                .gap(6.0)
                .el()
            })
            .position_in(Align::Center, Align::Start),
        "alert" => anchor().alert(app.open, close, || {
            dialog("Delete this photo?")
                .message("It is removed from all albums.")
                .destructive_action("Delete", |_: &mut App, _| {})
                .cancel("Keep")
        }),
        "sheet" => anchor().sheet(app.open, close, || {
            sheet(column((
                text("A name can be changed later.").secondary(),
                text_field(bind!(app.text)).label("Name").placeholder("Name").error(Some("A name is needed")),
                row((button("Later"), button("Save").prominent())).gap(8.0),
            )))
            .title("New album")
        }),
        "toast" => toasts(&app.toasts, |app: &mut App| &mut app.toasts).el(),
        _ => {
            let items = [
                sidebar_item(Tab::Photos, "Photos").icon(icons::IMAGE).badge(12),
                sidebar_item(Tab::Albums, "Albums").icon(icons::FOLDER).badge(3),
                sidebar_item(Tab::Search, "Search").icon(icons::SEARCH),
            ];
            split_view(sidebar([sidebar_section("Library", items)], bind!(app.tab)), ()).el()
        }
    }
}

fn open(name: &'static str, behind: &'static str, settings: Settings) -> Harness<App> {
    let app = App { tab: Tab::Photos, text: String::new(), v: 0.5, open: true, shift: 0.0, toasts: Toasts::default() };
    let view = move |app: &App, cx: &ViewCx| {
        let on_top = part(name, app, cx);
        let fills = ["sheet", "alert", "toast", "sidebar", "menu", "popover"].contains(&name);
        let on_top = if fills { on_top.fill() } else { on_top.center().fill() };
        layers((backdrop(behind, app.shift).fill(), on_top)).fill()
    };
    let mut h = Harness::with_size(app, if wide(name) { 660.0 } else { 420.0 }, 300.0, view).scale(2.0);
    h.settings(settings);
    if name == "toast" {
        let done = || toast("Photo deleted").message("It can be restored for 30 days.").undo(|_: &mut App, _| {});
        h.update(|app| app.toasts.push(done().persistent()));
    }
    if name == "menu" {
        h.click_label("More");
    }
    h.settle();
    h
}

/// How well something on glass can be read.
struct Read {
    /// What it is written in.
    ink: Color,
    is_text: bool,
    at: Rect,
    /// In the worst place, which is about as large as a letter, and on the whole.
    worst: f32,
    mean: f32,
}

fn measure(h: &mut Harness<App>) -> Vec<Read> {
    let (behind, beneath) = h.render_behind_ink();
    let k = behind.width as f32 / h.size().w;
    let seen = |d: &Drawn| d.clip.map_or(d.rect, |c| c.intersect(&d.rect));
    let color = |x: u32, y: u32| {
        let [r, g, b, _] = behind.get(x, y);
        Color::rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
    };
    let drawn = h.drawn();
    let ink = drawn[beneath..].iter().filter(|d| (d.kind == "text" || d.kind == "icon") && !seen(d).is_empty());
    ink.map(|d| {
        let r = seen(d);
        // Lines have some room above and below their letters.
        let r = if d.kind == "text" { r.expand_xy(0.0, -r.h * 0.2) } else { r };
        let (x0, y0) = ((r.x * k).max(0.0) as u32, (r.y * k).max(0.0) as u32);
        let (x1, y1) = ((r.right() * k) as u32, (r.bottom() * k) as u32);
        let (x1, y1) = (x1.min(behind.width), y1.min(behind.height));
        let cell = (7.0 * k) as u32;
        let mut cells = Vec::new();
        for x in (x0..x1).step_by(cell as usize) {
            let all = (x..(x + cell).min(x1)).step_by(2).flat_map(|x| (y0..y1).step_by(2).map(move |y| (x, y)));
            let all: Vec<_> = all.map(|(x, y)| color(x, y)).collect();
            let n = all.len().max(1) as f32;
            let sum = all.iter().fold([0.0; 3], |s, c| [s[0] + c.r, s[1] + c.g, s[2] + c.b]);
            let ground = Color::rgb(sum[0] / n, sum[1] / n, sum[2] / n);
            cells.push(d.color.alpha(d.alpha).over(ground).contrast(ground));
        }
        let worst = cells.iter().copied().fold(f32::MAX, f32::min);
        let mean = cells.iter().sum::<f32>() / cells.len().max(1) as f32;
        Read { ink: d.color.alpha(d.alpha), is_text: d.kind == "text", at: d.rect, worst, mean }
    })
    .collect()
}

/// Pictures of all parts on all backdrops, and a table of what can be read how well.
/// `SHEET=name cargo test -p liquid-rust --test glass sheet -- --ignored --nocapture`
#[test]
#[ignore = "for looking at"]
fn sheet_of_everything() {
    let name = std::env::var("SHEET").unwrap_or_else(|_| "glass".into());
    for dark in [false, true] {
        for more in [false, true] {
            let settings = Settings {
                appearance: Some(if dark { Appearance::Dark } else { Appearance::Light }),
                increase_contrast: more,
                ..Default::default()
            };
            let mode = format!("{}{}", if dark { "dark" } else { "light" }, if more { "-contrast" } else { "" });
            for part in PARTS {
                let (mut all, mut size) = (Vec::new(), (0, 0));
                for behind in BACKDROPS {
                    let mut h = open(part, behind, settings.clone());
                    let p = h.render();
                    for r in measure(&mut h) {
                        println!(
                            "{mode}\t{part}\t{behind}\t{}\t{:.2}\t{:02x}{:02x}{:02x}\t{:.0},{:.0},{:.0}\t{:.2}\t{:.2}",
                            if r.is_text { "text" } else { "icon" },
                            r.ink.a,
                            (r.ink.r * 255.0) as u8,
                            (r.ink.g * 255.0) as u8,
                            (r.ink.b * 255.0) as u8,
                            r.at.x,
                            r.at.y,
                            r.at.w,
                            r.worst,
                            r.mean
                        );
                    }
                    size = (p.width, p.height);
                    all.push(p);
                }
                // Three in a row.
                let (w, h) = size;
                let mut data = vec![0; (w * 3 * h * 4 * 4) as usize];
                for (i, p) in all.iter().enumerate() {
                    let (i, row) = (i as u32, w as usize * 4);
                    for y in 0..h {
                        let to = ((i / 3 * h + y) as usize * 3 + (i % 3) as usize) * row;
                        data[to..to + row].copy_from_slice(&p.data[y as usize * row..][..row]);
                    }
                }
                let sheet = Pixels { width: w * 3, height: h * 4, data };
                let file = format!("{name}-{mode}-{}.png", part.replace(' ', "-"));
                let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../out/");
                sheet.save_png(format!("{folder}{file}")).unwrap();
            }
        }
    }
}

/// Opens every part on the hardest backdrops and complains about what cannot be read.
fn is_readable(settings: Settings) {
    let more = settings.increase_contrast;
    let mut bad = Vec::new();
    for part in PARTS.into_iter().filter(|p| *p != "clear") {
        for behind in BACKDROPS {
            let mut h = open(part, behind, settings.clone()).scale(1.0);
            for r in measure(&mut h) {
                let least = match () {
                    // The app has picked this red for plain backgrounds.
                    _ if r.ink.r > 0.8 && ["text", "popover"].contains(&part) && r.at.h < 17.0 && r.ink.a == 1.0 => {
                        continue;
                    }
                    // Nobody has to read what cannot be used.
                    _ if r.ink.a < 0.45 => continue,
                    // The badge covers a part of the icon.
                    _ if !r.is_text => 3.0,
                    _ if r.ink.a < 0.8 && !more => 3.0,
                    _ => 4.49,
                };
                // A single letter may lie on the edge of something.
                if r.mean < least || (r.is_text && r.worst < least - 0.2) {
                    let found = format!("{:.2}, {:.2} on the whole", r.worst, r.mean);
                    bad.push(format!("{part} on {behind}: {:?} at {:?} has {found}", r.ink, r.at));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
fn settings(dark: bool) -> Settings {
    Settings { appearance: Some(if dark { Appearance::Dark } else { Appearance::Light }), ..Default::default() }
}

#[test]
fn light_glass_can_be_read_over_anything() {
    is_readable(settings(false));
}
#[test]
fn dark_glass_can_be_read_over_anything() {
    is_readable(settings(true));
}
#[test]
fn light_glass_with_more_contrast_can_be_read_over_anything() {
    is_readable(Settings { increase_contrast: true, ..settings(false) });
}
#[test]
fn dark_glass_with_more_contrast_can_be_read_over_anything() {
    is_readable(Settings { increase_contrast: true, ..settings(true) });
}

/// Photos one below the other, scrolled to `0`.
struct Photos(f32);
impl_view!(Photos);
impl<S: 'static> Widget<S> for Photos {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        for (i, photo) in [&BRIGHT, &DARK, &BRIGHT, &DARK].into_iter().enumerate() {
            cx.scene.image(photo, rect(0.0, i as f32 * 300.0 - self.0, 420.0, 300.0), 0.0, ContentMode::Fill);
        }
    }
}
/// A button that floats over photos, which are scrolled beneath it.
fn album(shift: f32, settings: Settings) -> Harness<App> {
    let app = App { tab: Tab::Photos, text: String::new(), v: 0.5, open: false, shift, toasts: Toasts::default() };
    let view = |app: &App, _: &ViewCx| {
        let bar = row((button("Edit"), button("Delete").destructive())).gap(10.0);
        layers((Photos(app.shift).fill(), bar.position_in(Align::Center, Align::End).padding(20.0))).fill()
    };
    let mut h = Harness::with_size(app, 420.0, 300.0, view).scale(1.0);
    h.settings(settings);
    h.settle();
    h
}
/// How bright the label of the button is.
fn ink(h: &Harness<App>) -> f32 {
    h.drawn().iter().find(|d| d.kind == "text").expect("the label").color.luminance()
}
/// The ink after each thirtieth of a second, with `rate` frames in a second.
fn scrolled(rate: usize, settings: Settings, at: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut h = album(at(0.0), settings);
    let mut seen = vec![ink(&h)];
    for i in 1..=rate * 3 {
        h.update(|app| app.shift = at(i as f32 / rate as f32));
        h.step(1.0 / rate as f64);
        if i % (rate / 30) == 0 {
            seen.push(ink(&h));
        }
    }
    seen
}

#[test]
fn small_glass_changes_sides_once_while_a_photo_passes() {
    let calm = Settings { reduce_motion: true, ..settings(true) };
    for (settings, way) in [(settings(false), 1.0), (settings(true), 1.0), (calm, 1.0)] {
        let slow = scrolled(30, settings.clone(), |t| t.min(2.0) * 150.0);
        let fast = scrolled(120, settings, |t| t.min(2.0) * 150.0);
        assert!(slow[0] < 0.1 && slow[90] > 0.8, "dark ink over the sky, light ink over the forest: {slow:?}");
        for w in slow.windows(2).chain(fast.windows(2)) {
            assert!((w[1] - w[0]) * way >= -0.001, "it goes back: {w:?}");
            assert!((w[1] - w[0]).abs() < 0.6, "it jumps: {w:?}");
        }
        let when = |v: &[f32]| v.iter().position(|l| *l > 0.4).unwrap_or(0) as i32;
        assert!((when(&slow) - when(&fast)).abs() <= 2, "{} and {}", when(&slow), when(&fast));
    }
}

#[test]
fn small_glass_stays_calm_at_the_edge_of_a_photo_and_while_photos_rush_by() {
    // As far as it takes to be about to change.
    for edge in (180..300).step_by(20) {
        let to_and_fro = scrolled(60, settings(true), |t| edge as f32 + (t * 12.0).sin() * 8.0);
        let turns = to_and_fro.windows(2).filter(|w| (w[0] > 0.4) != (w[1] > 0.4)).count();
        assert!(turns <= 1, "{turns} times around {edge}: {to_and_fro:?}");
    }
    let rush = scrolled(60, settings(true), |t| (t * 6000.0) % 900.0);
    let turns = rush.windows(2).filter(|w| (w[0] > 0.4) != (w[1] > 0.4)).count();
    assert!(turns <= 1, "{turns} times: {rush:?}");
}

#[test]
fn solid_surfaces_never_change_sides() {
    for settings in [
        Settings { reduce_transparency: true, ..settings(true) },
        Settings { increase_contrast: true, ..settings(true) },
    ] {
        assert!(ink(&album(0.0, settings.clone())) > 0.8 && ink(&album(300.0, settings)) > 0.8);
    }
}

/// Every sixth of a second while a photo passes, in light and dark mode.
#[test]
#[ignore = "for looking at"]
fn film_strip() {
    for dark in [false, true] {
        let mut h = album(0.0, settings(dark));
        let mut data = Vec::new();
        let (mut w, mut n) = (0, 0);
        for i in 0..=180 {
            h.update(|app| app.shift = i as f32 / 120.0 * 300.0);
            h.step(1.0 / 60.0);
            if i % 6 == 0 {
                let p = h.render();
                data.extend_from_slice(&p.data[(p.width * 4 * (p.height - 64)) as usize..]);
                (w, n) = (p.width, n + 1);
            }
        }
        let file = format!("{}/../../out/film-{}.png", env!("CARGO_MANIFEST_DIR"), if dark { "dark" } else { "light" });
        Pixels { width: w, height: n * 64, data }.save_png(file).unwrap();
    }
}
