use liquid_rust::*;

use crate::{Gallery, card, cards, setting};

#[derive(Clone, Copy, PartialEq)]
enum Speed {
    Slow,
    Normal,
    Fast,
}

pub struct State {
    presses: u32,
    wifi: bool,
    airplane: bool,
    toppings: [bool; 3],
    speed: Speed,
    volume: f32,
    price: (f32, f32),
    tickets: u8,
    stars: f32,
    align: u8,
    sort: u8,
}
impl Default for State {
    fn default() -> Self {
        State {
            presses: 0,
            wifi: true,
            airplane: false,
            toppings: [true, false, true],
            speed: Speed::Normal,
            volume: 0.6,
            price: (25.0, 70.0),
            tickets: 2,
            stars: 4.0,
            align: 0,
            sort: 0,
        }
    }
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.controls;
    let press = |a: &mut Gallery, _: &mut Cx| a.controls.presses += 1;
    let buttons = card(
        "Buttons",
        cx,
        column((
            wrap_row(
                10.0,
                (
                    button("Glass").on_press(press),
                    button("Prominent").prominent().on_press(press),
                    button("Bordered").bordered().on_press(press),
                    button("Plain").plain().on_press(press),
                ),
            ),
            wrap_row(
                10.0,
                (
                    icon_button(icons::HEART, "Like").on_press(press),
                    icon_button(icons::SHARE, "Share").on_press(press),
                    icon_button(icons::PLUS, "Add").prominent().on_press(press),
                    button("Delete").icon(icons::TRASH).destructive().on_press(press),
                    button("Off").disabled(true),
                ),
            ),
            wrap_row(
                10.0,
                [("Small", ControlSize::Small), ("Regular", ControlSize::Regular), ("Large", ControlSize::Large)]
                    .map(|(l, size)| button(l).prominent().on_press(press).control_size(size)),
            ),
            text(format!("Pressed {} times", s.presses)).footnote().secondary().tabular(),
        ))
        .gap(12.0),
    );
    let switches = card(
        "Switches and boxes",
        cx,
        column((
            setting("Wi-Fi", toggle("Wi-Fi", bind!(app.controls.wifi)).hide_label()),
            setting("Flight mode", toggle("Flight mode", bind!(app.controls.airplane)).hide_label()),
            divider(),
            column(
                ["Tomato", "Olives", "Basil"]
                    .iter()
                    .enumerate()
                    .map(|(i, l)| {
                        checkbox(*l, s.toppings[i]).on_change(move |a: &mut Gallery, v, _| a.controls.toppings[i] = v)
                    })
                    .collect::<Vec<_>>(),
            )
            .gap(4.0),
        ))
        .gap(10.0)
        .items(Align::Stretch),
    );
    let speeds = [(Speed::Slow, "Slow"), (Speed::Normal, "Normal"), (Speed::Fast, "Fast")];
    let choices = card(
        "Choices",
        cx,
        column((
            segmented(speeds, bind!(app.controls.speed)).label("Speed").fill_width(),
            row((
                segmented(
                    [
                        (0, icons::TEXT_ALIGN_START, "Left"),
                        (1, icons::TEXT_ALIGN_CENTER, "Centre"),
                        (2, icons::TEXT_ALIGN_END, "Right"),
                    ],
                    bind!(app.controls.align),
                )
                .label("Alignment")
                .icons_only(),
                spacer(),
                picker([(0, "Newest"), (1, "Oldest"), (2, "Name")], bind!(app.controls.sort)).label("Sort by"),
            )),
            radio_group(speeds, bind!(app.controls.speed)).label("Speed"),
        ))
        .gap(14.0)
        .items(Align::Stretch),
    );
    let sliders = card(
        "Sliders",
        cx,
        column((
            slider(0.0..=1.0, bind!(app.controls.volume)).label("Volume").icons(icons::VOLUME, icons::VOLUME_2),
            slider(0.0..=1.0, bind!(app.controls.volume))
                .label("Volume in steps")
                .step(0.1)
                .ticks(11)
                .tint(cx.theme.colors.green),
            setting("Price", text(format!("{:.0} to {:.0} €", s.price.0, s.price.1)).secondary().tabular()),
            range_slider(0.0..=100.0, bind!(app.controls.price)).step(5.0).label("Price").tint(cx.theme.colors.orange),
        ))
        .gap(10.0)
        .items(Align::Stretch),
    );
    let numbers = card(
        "Numbers",
        cx,
        column((
            setting("Tickets", stepper(0..=9, bind!(app.controls.tickets)).label("Tickets").show_value()),
            setting("Your rating", rating(bind!(app.controls.stars)).half_steps().label("Your rating")),
        ))
        .gap(10.0)
        .items(Align::Stretch),
    );
    cards(vec![buttons, switches, choices, sliders, numbers])
}
