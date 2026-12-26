use liquid_rust::*;

use crate::{Gallery, cards, setting};

pub struct State {
    progress: f32,
    page: usize,
    tags: Vec<&'static str>,
    quiet: bool,
    stacked: bool,
    /// Which of the two weeks the charts show.
    earlier: bool,
}
impl Default for State {
    fn default() -> Self {
        State {
            progress: 0.62,
            page: 1,
            tags: vec!["Design", "Rust", "Glass"],
            quiet: false,
            stacked: false,
            earlier: false,
        }
    }
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let (s, k) = (&app.indicators, &cx.theme.colors);
    let card = |title: &str, content: El<Gallery>| crate::card(title, cx, content);
    let progress = card(
        "Progress",
        column((
            slider(0.0..=1.0, bind!(app.indicators.progress)).label("Progress of the examples"),
            progress_bar(s.progress).label("Copying"),
            indeterminate_bar().label("Connecting"),
            row((
                spinner(),
                progress_ring(s.progress).show_percent().size(54.0).label("Synced"),
                gauge(0.0..=100.0, s.progress * 100.0).size(84.0),
            ))
            .gap(26.0),
        ))
        .gap(16.0)
        .items(Align::Stretch)
        .el(),
    );
    let rings = card(
        "Goals",
        row((
            goal_rings([goal("Move", 1.2, k.pink), goal("Exercise", s.progress, k.green), goal("Stand", 0.75, k.cyan)])
                .size(130.0),
            column((
                label(icons::FLAME, "Move").icon_color(k.pink),
                label(icons::PERSON_RUNNING, "Exercise").icon_color(k.green),
                label(icons::CLOCK, "Stand").icon_color(k.cyan),
            )),
        ))
        .gap(24.0)
        .el(),
    );
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let (rides, walks) = if s.earlier {
        ([6.4, 3.0, 7.2, 2.1, 8.8, 4.6, 10.3], [2.6, 3.8, 1.2, 4.4, 1.9, 5.1, 3.3])
    } else {
        ([4.2, 6.1, 3.4, 7.8, 5.0, 9.1, 2.6], [1.8, 2.4, 3.1, 1.2, 2.9, 4.0, 4.6])
    };
    let week = days.into_iter().zip(rides.into_iter().zip(walks).map(|(a, b)| [a, b]));
    let bars = bar_chart(week)
        .series(["Rides", "Walks"])
        .label("Distance per day")
        .format(|v| format!("{} km", (v * 10.0).round() / 10.0));
    let bars = if s.stacked { bars.stacked() } else { bars };
    let other = if s.earlier { "This week" } else { "Last week" };
    let distance = card(
        "Distance",
        column((
            row((
                segmented([(false, "Grouped"), (true, "Stacked")], bind!(app.indicators.stacked)).label("Bars"),
                spacer(),
                button(other).on_press(|a: &mut Gallery, _| a.indicators.earlier ^= true),
            )),
            bars.height(190.0),
        ))
        .gap(16.0)
        .items(Align::Stretch)
        .el(),
    );
    let hours = (0..24).map(|h| {
        let t = (h as f32 - 14.0) / 24.0 * std::f32::consts::TAU;
        let shift = if s.earlier { 3.0 } else { 0.0 };
        (format!("{h}:00"), [6.0 - shift + 7.0 * t.cos(), 1.0 + shift + 4.0 * (t + 0.4).cos()])
    });
    let weather = card(
        "Temperature",
        line_chart(hours)
            .series(["Kyoto", "Oslo"])
            .area()
            .label("Temperature")
            // Without a minus in front of zero.
            .format(|v| format!("{}°", v.round() + 0.0).replace('-', "\u{2212}"))
            .height(180.0)
            .el(),
    );
    let storage = card(
        "Storage",
        donut_chart([("Photos", 48.0), ("Apps", 21.0), ("Music", 9.0), ("Mail", 4.5)])
            .label("Storage")
            .format(|v| format!("{} GB", Locale::shared().number(v.into(), (v.fract() != 0.0) as usize)))
            .el(),
    );
    let chips = s.tags.iter().map(|t| {
        let tag = *t;
        chip(tag)
            .on_remove(format!("Remove {tag}"), move |a: &mut Gallery, _| a.indicators.tags.retain(|t| *t != tag))
            .el()
    });
    let mut chips: Vec<_> = chips.collect();
    chips.push(chip("Quiet").icon(icons::BELL_OFF).selected(bind!(app.indicators.quiet)).el());
    let small = card(
        "Small things",
        column((
            wrap_row(8.0, chips),
            row((
                badge_dot().over(icon(icons::MAIL).size(24.0)),
                badge(12).over(icon(icons::BELL).size(24.0)),
                badge("New").color(k.green),
                spacer(),
                kbd("cmd+shift+p"),
            ))
            .gap(22.0),
            setting(
                "Team",
                avatar_stack(["Ada Lovelace", "Alan Turing", "Grace Hopper", "Linus Torvalds", "Kay"].map(avatar))
                    .max(4),
            ),
            setting("Page", page_dots(5, bind!(app.indicators.page)).label("Page")),
        ))
        .gap(14.0)
        .items(Align::Stretch)
        .el(),
    );
    let loading =
        card("Loading", row((skeleton_circle(44.0), skeleton_text(3).flex(1.0))).gap(14.0).items(Align::Start).el());
    let empty = card(
        "Nothing yet",
        empty_state(icons::TELESCOPE, "No stars found")
            .message("Try again when it is dark.")
            .action(button("Look again").prominent())
            .el(),
    );
    cards(vec![progress, distance, rings, weather, storage, small, empty, loading])
}
