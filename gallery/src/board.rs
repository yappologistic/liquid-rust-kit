use liquid_rust::*;

use crate::Gallery;

const PILES: [&str; 3] = ["Ideas", "Planned", "Done"];

#[derive(Clone, Copy)]
struct Task {
    title: &'static str,
    about: &'static str,
    icon: Icon,
    pile: usize,
}
/// What is dragged: the number of a task.
#[derive(Clone, Copy)]
struct TaskId(usize);

pub struct State {
    tasks: Vec<Task>,
}
impl Default for State {
    fn default() -> Self {
        let tasks = [
            ("Night train", "To the coast", icons::MOON, 0),
            ("Cooking class", "For four", icons::HEART, 0),
            ("Old town walk", "Two hours", icons::MAP, 0),
            ("Museum", "Closed on Mondays", icons::IMAGE, 1),
            ("Concert", "Friday at eight", icons::MUSIC, 1),
            ("Book the hotel", "Three nights", icons::HOUSE, 2),
        ];
        State { tasks: tasks.map(|(title, about, icon, pile)| Task { title, about, icon, pile }).to_vec() }
    }
}
impl State {
    /// Moves a task to the end of a pile.
    fn put(&mut self, TaskId(id): TaskId, pile: usize) {
        self.tasks[id].pile = pile;
    }
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let piles = [0, 1, 2].map(|i| pile(app, cx, i));
    if cx.is_compact() {
        return scroll(row(piles.map(|p| p.width(236.0))).gap(12.0).items(Align::Stretch)).horizontal().el();
    }
    row(piles.map(|p| p.flex(1.0))).gap(14.0).items(Align::Stretch).el()
}

fn pile(app: &Gallery, cx: &ViewCx, pile: usize) -> El<Gallery> {
    let tasks = app.board.tasks.iter().enumerate().filter(|(_, t)| t.pile == pile);
    let cards: Vec<_> = tasks.map(|(i, t)| task(cx, TaskId(i), t)).collect();
    let head = row((text(PILES[pile]).headline().flex(1.0), text(cards.len().to_string()).secondary().tabular()));
    // Around the cards is room for their shadows, which the scrolling area would cut off.
    let cards = column(cards).gap(10.0).items(Align::Stretch).padding((8.0, 12.0));
    column((head.padding(Insets { top: 12.0, left: 16.0, right: 16.0, bottom: 0.0 }), scroll(cards).flex(1.0)))
        .items(Align::Stretch)
        .background(cx.theme.colors.tertiary_fill, 24.0)
        .on_drop(move |app: &mut Gallery, id, _| app.board.put(id, pile))
        .key(pile)
}

fn task(cx: &ViewCx, id: TaskId, t: &Task) -> El<Gallery> {
    let title = column((text(t.title).medium(), text(t.about).footnote().secondary())).gap(2.0);
    // The same without dragging.
    let places = PILES.iter().enumerate().filter(|(i, _)| *i != t.pile);
    let items = places.map(|(i, name)| menu_item(*name).on_select(move |app: &mut Gallery, _| app.board.put(id, i)));
    card(row((icon(t.icon).color(cx.theme.colors.blue), title)).gap(12.0))
        .draggable(id)
        .context_menu(menu([menu_header("Move to")].into_iter().chain(items)))
        .key(id.0)
}
