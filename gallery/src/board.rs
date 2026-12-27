use liquid_rust::*;

use crate::Gallery;

const PILES: [&str; 3] = ["Ideas", "Planned", "Done"];

#[derive(Clone, Copy, PartialEq)]
struct Task {
    id: usize,
    title: &'static str,
    about: &'static str,
    icon: Icon,
    pile: usize,
}
/// What is dragged.
#[derive(Clone, Copy)]
struct TaskId(usize);

pub struct State {
    /// In the order they have in their piles.
    tasks: Vec<Task>,
    past: History<Vec<Task>>,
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
        let tasks = tasks.into_iter().enumerate();
        let tasks = tasks.map(|(id, (title, about, icon, pile))| Task { id, title, about, icon, pile }).collect();
        State { tasks, past: History::default() }
    }
}
impl State {
    /// Moves a task to a pile, with `before` others above it, or to the end if there are fewer.
    fn put(&mut self, TaskId(id): TaskId, pile: usize, before: usize) {
        let Some(from) = self.tasks.iter().position(|t| t.id == id) else { return };
        self.past.record(&self.tasks);
        let task = Task { pile, ..self.tasks.remove(from) };
        let next = self.tasks.iter().enumerate().filter(|(_, t)| t.pile == pile).nth(before);
        self.tasks.insert(next.map_or(self.tasks.len(), |(i, _)| i), task);
    }
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let piles = [0, 1, 2].map(|i| pile(app, cx, i));
    if cx.is_compact() {
        return scroll(row(piles.map(|p| p.width(236.0))).gap(12.0).items(Align::Stretch)).horizontal().el();
    }
    row(piles.map(|p| p.flex(1.0))).gap(14.0).items(Align::Stretch).shortcut("cmd+z", |app: &mut Gallery, _| {
        app.board.past.undo(&mut app.board.tasks);
    })
}

fn pile(app: &Gallery, cx: &ViewCx, pile: usize) -> El<Gallery> {
    let tasks = app.board.tasks.iter().filter(|t| t.pile == pile);
    let n = tasks.clone().count();
    let cards: Vec<_> = tasks.enumerate().map(|(i, t)| task(cx, t, i, i + 1 == n)).collect();
    let head = row((text(PILES[pile]).headline().flex(1.0), text(n.to_string()).secondary().tabular()));
    // Around the cards is room for their shadows, which the scrolling area would cut off.
    let cards = column(cards).gap(10.0).items(Align::Stretch).padding((8.0, 12.0));
    let cards = cards.on_drop_between(move |app: &mut Gallery, id, to, _| app.board.put(id, pile, to));
    column((head.padding(Insets { top: 12.0, left: 16.0, right: 16.0, bottom: 0.0 }), scroll(cards).flex(1.0)))
        .items(Align::Stretch)
        .background(cx.theme.colors.tertiary_fill, 24.0)
        .on_drop(move |app: &mut Gallery, id, _| app.board.put(id, pile, usize::MAX))
        .key(pile)
}

/// `at` is its position in the pile, which ends there if it is the `last`.
fn task(cx: &ViewCx, t: &Task, at: usize, last: bool) -> El<Gallery> {
    let (id, pile) = (TaskId(t.id), t.pile);
    let title = column((text(t.title).medium(), text(t.about).footnote().secondary())).gap(2.0);
    // The same without dragging.
    let to = |name: &str, pile: usize, before: usize| {
        menu_item(name).on_select(move |app: &mut Gallery, _| app.board.put(id, pile, before))
    };
    let within = [to("Up", pile, at.saturating_sub(1)).disabled(at == 0), to("Down", pile, at + 1).disabled(last)];
    let others = PILES.iter().enumerate().filter(|(i, _)| *i != pile).map(|(i, name)| to(name, i, usize::MAX));
    card(row((icon(t.icon).color(cx.theme.colors.blue), title)).gap(12.0))
        .draggable(id)
        .context_menu(menu([menu_header("Move to")].into_iter().chain(others).chain([menu_separator()]).chain(within)))
        .key(t.id)
}
