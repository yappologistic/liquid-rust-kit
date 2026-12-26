//! Switches, sliders, segmented controls and their relatives in a small home app.
//!
//! `cargo run -p liquid-rust --example controls`

use liquid_rust::*;

#[derive(Clone, Copy, PartialEq)]
enum Room {
    Living,
    Kitchen,
    Bedroom,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Auto,
    Heat,
    Cool,
}

pub struct Home {
    room: Room,
    lights: bool,
    night_mode: bool,
    brightness: f32,
    /// Saved only when the slider is released.
    saved_brightness: f32,
    warmth: i32,
    volume: f32,
    bands: [f32; 5],
    comfort: (f32, f32),
    mode: Mode,
    /// Whether the speaker in each room plays.
    speakers: [bool; 3],
    guests: u8,
    stars: f32,
}

impl Default for Home {
    fn default() -> Self {
        Home {
            room: Room::Living,
            lights: true,
            night_mode: false,
            brightness: 0.7,
            saved_brightness: 0.7,
            warmth: 40,
            volume: 0.45,
            bands: [0.7, 0.55, 0.4, 0.5, 0.65],
            comfort: (19.0, 23.5),
            mode: Mode::Auto,
            speakers: [true, false, true],
            guests: 4,
            stars: 3.5,
        }
    }
}

pub fn view(app: &Home, cx: &ViewCx) -> El<Home> {
    let rooms = [
        (Room::Living, icons::SOFA, "Living room"),
        (Room::Kitchen, icons::COOKING_POT, "Kitchen"),
        (Room::Bedroom, icons::BED, "Bedroom"),
    ];
    let page = column((
        segmented(rooms, bind!(app.room)).label("Room").align(Align::Center),
        // Two columns, or one in a narrow window.
        masonry(320.0, 16.0, [lights(app, cx), sound(app, cx), climate(app, cx), evening(app, cx)]),
    ))
    .gap(20.0)
    .items(Align::Stretch)
    .max_width(960.0)
    .padding(24.0)
    .position_in(Align::Center, Align::Start);
    scroll(page).el()
}

fn lights(app: &Home, cx: &ViewCx) -> El<Home> {
    let brightness = slider(0.0..=1.0, bind!(app.brightness))
        .label("Brightness")
        .icons(icons::SUN_DIM, icons::SUN)
        .format(|v| format!("{:.0} percent", v * 100.0))
        // Dragging updates the interface all the time, but saves only once.
        .on_commit(|app, v, _| app.saved_brightness = v);
    let warmth = slider(0..=100, bind!(app.warmth)).step(10).ticks(11).label("Warmth");
    card(
        "Lights",
        cx,
        column((
            setting("Ceiling lamp", toggle("Ceiling lamp", bind!(app.lights)).hide_label()),
            column((
                setting("Brightness", percent(app.saved_brightness)),
                brightness,
                setting("Warmth", percent(app.warmth as f32 / 100.0)),
                warmth.tint(cx.theme.colors.orange),
                setting("Night mode", toggle("Night mode", bind!(app.night_mode)).hide_label()),
            ))
            .gap(10.0)
            .disabled(!app.lights),
        ))
        .gap(10.0),
    )
}

fn climate(app: &Home, cx: &ViewCx) -> El<Home> {
    let modes = [(Mode::Auto, "Automatic"), (Mode::Heat, "Only heat"), (Mode::Cool, "Only cool")];
    let (low, high) = app.comfort;
    card(
        "Climate",
        cx,
        column((
            setting("Comfort zone", text(format!("{low:.1} to {high:.1} °C")).secondary().tabular()),
            range_slider(14.0..=28.0, bind!(app.comfort)).step(0.5).label("Comfort zone").tint(cx.theme.colors.green),
            radio_group(modes, bind!(app.mode)).label("Mode"),
        ))
        .gap(10.0),
    )
}

fn sound(app: &Home, cx: &ViewCx) -> El<Home> {
    let bands: Vec<_> = (0..app.bands.len())
        .map(|i| {
            slider(0.0..=1.0, app.bands[i])
                .on_change(move |app: &mut Home, v, _| app.bands[i] = v)
                .label(format!("Band {}", i + 1))
                .vertical()
                .control_size(ControlSize::Small)
                .height(96.0)
        })
        .collect();
    let on = app.speakers.iter().filter(|s| **s).count();
    let all = on == app.speakers.len();
    let speaker = |name: &str, i: usize| {
        checkbox(name, app.speakers[i]).on_change(move |app: &mut Home, on, _| app.speakers[i] = on)
    };
    let speakers = column((
        checkbox("All speakers", all).mixed(on > 0 && !all).on_change(|app: &mut Home, on, _| app.speakers = [on; 3]),
        column((speaker("Shelf", 0), speaker("Ceiling", 1), speaker("Terrace", 2)))
            .gap(2.0)
            .padding((4.0, 0.0, 0.0, 24.0)),
    ));
    card(
        "Sound",
        cx,
        column((
            slider(0.0..=1.0, bind!(app.volume)).label("Volume").icons(icons::VOLUME, icons::VOLUME_2),
            row((speakers.flex(1.0), row(bands).gap(if cx.is_compact() { 0.0 } else { 4.0 }))).items(Align::Center),
        ))
        .gap(12.0),
    )
}

fn evening(app: &Home, cx: &ViewCx) -> El<Home> {
    card(
        "Movie night",
        cx,
        column((
            setting("Guests", stepper(1..=12, bind!(app.guests)).show_value().label("Guests")),
            setting("Last film", rating(bind!(app.stars)).half_steps().label("Last film")),
        ))
        .gap(10.0),
    )
}

/// A titled group on its own surface.
fn card(title: &str, cx: &ViewCx, content: Stack<Home>) -> El<Home> {
    column((text(title).headline().as_heading(), content.items(Align::Stretch)))
        .gap(12.0)
        .items(Align::Stretch)
        .padding(18.0)
        .background(cx.theme.colors.surface, 22.0)
}
/// A label with something at the other end of the line.
fn setting(label: &str, control: impl View<Home>) -> El<Home> {
    row((text(label), spacer(), control)).el()
}
fn percent(v: f32) -> Text {
    text(Locale::shared().percent(v.into())).secondary().tabular()
}

fn main() -> Result<(), AppError> {
    App::new(Home::default(), view).title("Home").size(760.0, 640.0).run()
}
