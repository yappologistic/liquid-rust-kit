use liquid_rust::*;

use crate::{Gallery, card};

#[derive(Default)]
pub struct State {
    query: String,
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let k = &cx.theme.colors;
    let roles = [
        ("Large title", TextRole::LargeTitle),
        ("Title", TextRole::Title),
        ("Title 2", TextRole::Title2),
        ("Title 3", TextRole::Title3),
        ("Headline", TextRole::Headline),
        ("Body", TextRole::Body),
        ("Callout", TextRole::Callout),
        ("Subheadline", TextRole::Subheadline),
        ("Footnote", TextRole::Footnote),
        ("Caption", TextRole::Caption),
    ];
    let scale = column(
        roles
            .iter()
            .map(|(name, role)| {
                let size = role.style(&cx.theme).size;
                row((text(*name).role(*role).flex(1.0), text(size.to_string()).footnote().secondary().tabular()))
                    .items(Align::Baseline)
            })
            .collect::<Vec<_>>(),
    )
    .items(Align::Stretch);
    let colors = [
        ("Red", k.red),
        ("Orange", k.orange),
        ("Yellow", k.yellow),
        ("Green", k.green),
        ("Mint", k.mint),
        ("Teal", k.teal),
        ("Cyan", k.cyan),
        ("Blue", k.blue),
        ("Indigo", k.indigo),
        ("Purple", k.purple),
        ("Pink", k.pink),
        ("Brown", k.brown),
    ]
    .map(|(name, c)| {
        column((View::<Gallery>::background((), c, 14.0).fill_width().height(68.0), text(name).caption().secondary()))
            .gap(4.0)
            .items(Align::Stretch)
    });
    let query = app.styles.query.trim().to_lowercase().replace(' ', "-");
    let found: Vec<Icon> = icons::ALL.iter().copied().filter(|i| i.name.contains(&query)).collect();
    let shown = found
        .iter()
        .take(96)
        .map(|i| icon(*i).size(22.0).position_in(Align::Center, Align::Center).height(44.0).tooltip(i.name));
    let icon_card = card(
        "Icons",
        cx,
        column((
            search_field(bind!(app.styles.query))
                .placeholder(format!("Search {} icons", icons::ALL.len()))
                .label("Search icons"),
            grid(44.0, 4.0, shown.collect::<Vec<_>>()),
            text(match found.len() {
                0 => "Nothing found".to_owned(),
                n if n > 96 => format!("and {} more", n - 96),
                n => format!("{n} found"),
            })
            .footnote()
            .secondary(),
        ))
        .items(Align::Stretch),
    );
    column((
        grid_columns(
            if cx.is_compact() { 1 } else { 2 },
            16.0,
            [card("Type", cx, scale), card("Colours", cx, grid_columns(4, 12.0, colors))],
        ),
        icon_card,
    ))
    .gap(16.0)
    .items(Align::Stretch)
    .el()
}
