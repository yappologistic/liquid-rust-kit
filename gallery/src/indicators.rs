use liquid_rust::*;

use crate::{Gallery, cards, setting};

pub struct State {
    progress: f32,
    page: usize,
    tags: Vec<&'static str>,
    quiet: bool,
}
impl Default for State {
    fn default() -> Self {
        State { progress: 0.62, page: 1, tags: vec!["Design", "Rust", "Glass"], quiet: false }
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
                progress_ring(s.progress).show_percent().size(54.0),
                gauge(s.progress * 100.0, 0.0..=100.0).size(84.0),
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
    let week = [("Mon", 4.2), ("Tue", 6.1), ("Wed", 3.4), ("Thu", 7.8), ("Fri", 5.0), ("Sat", 9.1), ("Sun", 2.6)];
    let charts = card(
        "Charts",
        column((
            bar_chart(week).label("Kilometres per day").format(|v| format!("{v:.1} km")).height(130.0),
            line_chart(week).label("Trend").format(|v| format!("{v:.1} km")).height(90.0),
        ))
        .gap(14.0)
        .items(Align::Stretch)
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
    cards(vec![progress, rings, charts, small, empty, loading])
}
