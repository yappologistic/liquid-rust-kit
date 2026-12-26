use liquid_rust::*;

use crate::wallpaper::DUNES;
use crate::{Gallery, card, cards, setting};

#[derive(Clone, Copy, PartialEq)]
enum Crust {
    Thin,
    Classic,
    Deep,
}

pub struct State {
    playing: bool,
    volume: f32,
    bands: [f32; 7],
    crust: Crust,
    toppings: [bool; 4],
    pizzas: u8,
    price: (f32, f32),
    stars: f32,
    sort: u8,
    parking: bool,
    favourite: bool,
    align: u8,
    pace: u8,
    silent: bool,
    wifi: bool,
    light: f32,
}
impl Default for State {
    fn default() -> Self {
        State {
            playing: true,
            volume: 0.6,
            bands: [0.72, 0.6, 0.45, 0.4, 0.5, 0.66, 0.8],
            crust: Crust::Classic,
            toppings: [true, false, true, false],
            pizzas: 2,
            price: (60.0, 140.0),
            stars: 4.0,
            sort: 0,
            parking: true,
            favourite: true,
            align: 0,
            pace: 1,
            silent: false,
            wifi: true,
            light: 0.7,
        }
    }
}

const TOPPINGS: [(&str, f32); 4] = [("Tomatoes", 0.8), ("Olives", 1.2), ("Fresh basil", 0.6), ("Artichokes", 1.9)];

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    cards(vec![speaker(app, cx), pizza(app, cx), rooms(app, cx), home(app, cx), buttons(app, cx)])
}

/// What says that a button works where nothing else would change.
fn say(what: &'static str) -> impl Fn(&mut Gallery, &mut Cx) + 'static {
    move |app, _| {
        app.toasts.push(toast(what).kind(ToastKind::Success));
    }
}

fn speaker(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.controls;
    let play = if s.playing { (icons::PAUSE, "Pause") } else { (icons::PLAY, "Play") };
    let play = icon_button(play.0, play.1)
        .prominent()
        .on_press(|a: &mut Gallery, _| a.controls.playing = !a.controls.playing)
        .control_size(ControlSize::Large);
    let title = column((text("Slow light").headline(), text("The Dunes").footnote().secondary())).gap(2.0);
    let bands = s.bands.iter().enumerate().map(|(i, v)| {
        slider(0.0..=1.0, *v)
            .on_change(move |a: &mut Gallery, v, _| a.controls.bands[i] = v)
            .label(format!("Band {}", i + 1))
            .vertical()
            .height(92.0)
    });
    card(
        "Listen",
        cx,
        column((
            DUNES.height(132.0).clip(14.0),
            row((title.flex(1.0), play)),
            slider(0.0..=1.0, bind!(app.controls.volume)).label("Volume").icons(icons::VOLUME, icons::VOLUME_2),
            row(bands.collect::<Vec<_>>()).justify(Justify::SpaceBetween),
        ))
        .gap(14.0)
        .items(Align::Stretch),
    )
}

fn pizza(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.controls;
    let crusts = [(Crust::Thin, "Thin"), (Crust::Classic, "Classic"), (Crust::Deep, "Deep")];
    let toppings = TOPPINGS.iter().enumerate().map(|(i, (name, price))| {
        let on = checkbox(*name, s.toppings[i]).on_change(move |a: &mut Gallery, v, _| a.controls.toppings[i] = v);
        row((
            on.flex(1.0),
            text(format!("{} €", cx.locale.number((*price).into(), 2))).footnote().secondary().tabular(),
        ))
    });
    let extra: f32 = TOPPINGS.iter().zip(s.toppings).filter(|(_, on)| *on).map(|(t, _)| t.1).sum();
    let total = s.pizzas as f32 * (8.5 + extra);
    card(
        "Order a pizza",
        cx,
        column((
            segmented(crusts, bind!(app.controls.crust)).label("Crust").fill_width(),
            column(toppings.collect::<Vec<_>>()).gap(6.0).items(Align::Stretch),
            divider(),
            setting("Pizzas", stepper(1..=9, bind!(app.controls.pizzas)).label("Pizzas").show_value()),
            button(format!("Order for {} €", cx.locale.number(total.into(), 2)))
                .prominent()
                .on_press(say("On its way"))
                .fill_width(),
        ))
        .gap(14.0)
        .items(Align::Stretch),
    )
}

fn rooms(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.controls;
    let sort = [(0, "Best first"), (1, "Lowest price"), (2, "Nearest")];
    let (low, high) = s.price;
    card(
        "Find a room",
        cx,
        column((
            setting("Price per night", text(format!("{low:.0} to {high:.0} €")).secondary().tabular()),
            range_slider(20.0..=300.0, bind!(app.controls.price)).step(5.0).label("Price per night"),
            setting("Guests gave it", rating(bind!(app.controls.stars)).half_steps().label("Guests gave it")),
            setting("Order", picker(sort, bind!(app.controls.sort)).label("Order")),
            setting("With parking", toggle("With parking", bind!(app.controls.parking)).hide_label()),
        ))
        .gap(10.0)
        .items(Align::Stretch),
    )
}

fn home(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.controls;
    let line = |i: Icon, color, name: &str| label(i, name).icon_color(color).flex(1.0);
    let k = &cx.theme.colors;
    card(
        "At home",
        cx,
        column((
            row((line(icons::WIFI, k.blue, "Wi-Fi"), toggle("Wi-Fi", bind!(app.controls.wifi)).hide_label())),
            row((line(icons::BELL_OFF, k.purple, "Silent"), toggle("Silent", bind!(app.controls.silent)).hide_label())),
            row((line(icons::LAMP, k.orange, "Lamp"), text(cx.locale.percent(s.light.into())).secondary().tabular())),
            slider(0.0..=1.0, bind!(app.controls.light)).step(0.1).ticks(11).label("Lamp").tint(k.orange),
            divider(),
            radio_group([(0, "Quiet fan"), (1, "Normal fan"), (2, "Strong fan")], bind!(app.controls.pace))
                .label("Fan"),
        ))
        .gap(12.0)
        .items(Align::Stretch),
    )
}

/// All kinds and sizes side by side.
fn buttons(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let sizes = [("Small", ControlSize::Small), ("Regular", ControlSize::Regular), ("Large", ControlSize::Large)];
    let align = [
        (0, icons::TEXT_ALIGN_START, "Left"),
        (1, icons::TEXT_ALIGN_CENTER, "Centre"),
        (2, icons::TEXT_ALIGN_END, "Right"),
    ];
    card(
        "Buttons",
        cx,
        column((
            wrap_row(
                10.0,
                (
                    button("Glass").on_press(say("Glass")),
                    button("Prominent").prominent().on_press(say("Prominent")),
                    button("Bordered").bordered().on_press(say("Bordered")),
                    button("Plain").plain().on_press(say("Plain")),
                ),
            ),
            wrap_row(
                10.0,
                (
                    button("Delete").icon(icons::TRASH).destructive().on_press(say("Deleted")),
                    icon_button(icons::SHARE, "Share").on_press(say("Shared")),
                    icon_button(icons::PLUS, "Add").prominent().on_press(say("Added")),
                    button("Not now").disabled(true),
                ),
            ),
            wrap_row(10.0, sizes.map(|(l, size)| button(l).bordered().on_press(say(l)).control_size(size))),
            row((
                chip("Favourite").icon(icons::HEART).selected(bind!(app.controls.favourite)),
                spacer(),
                segmented(align, bind!(app.controls.align)).label("Alignment").icons_only(),
            )),
        ))
        .gap(14.0),
    )
}
