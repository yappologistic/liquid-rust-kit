//! Dragging views to others inside the window.

use liquid_rust::accesskit::Role;
use liquid_rust::*;

#[derive(Clone, Copy, PartialEq, Debug)]
struct CardId(u32);

struct Card {
    id: u32,
    title: &'static str,
    done: bool,
    opened: bool,
}
struct Board {
    cards: Vec<Card>,
}
impl Board {
    fn new() -> Self {
        let titles = ["Write the report", "Call Ada", "Book a train", "Water the plants"];
        let cards = titles.iter().zip(1..).map(|(title, id)| Card { id, title, done: id == 4, opened: false });
        Board { cards: cards.collect() }
    }
    fn done(&self) -> Vec<u32> {
        self.cards.iter().filter(|c| c.done).map(|c| c.id).collect()
    }
}
fn pile(app: &Board, name: &str, done: bool, cx: &ViewCx) -> El<Board> {
    let cards = app.cards.iter().filter(|c| c.done == done).map(|c| {
        let id = c.id;
        card(text(c.title))
            .on_tap(move |app: &mut Board, _| app.cards.iter_mut().filter(|c| c.id == id).for_each(|c| c.opened = true))
            .draggable(CardId(id))
            .key(id)
    });
    column((text(name).headline(), column(cards.collect::<Vec<_>>()).gap(8.0).items(Align::Stretch)))
        .gap(12.0)
        .items(Align::Stretch)
        .padding(14.0)
        .background(cx.theme.colors.tertiary_fill, 24.0)
        .flex(1.0)
        .on_drop(move |app: &mut Board, CardId(id), _| {
            app.cards.iter_mut().filter(|c| c.id == id).for_each(|c| c.done = done);
        })
        .access_label(format!("{name} pile"))
}
fn board(app: &Board, cx: &ViewCx) -> El<Board> {
    row((pile(app, "To do", false, cx), pile(app, "Done", true, cx))).items(Align::Stretch).gap(16.0).padding(20.0)
}
fn harness() -> Harness<Board> {
    let mut h = Harness::with_size(Board::new(), 560.0, 420.0, board).scale(2.0);
    h.settle();
    h
}
/// Moves the pressed pointer in steps, as a hand does.
fn carry<S>(from: Point, to: Point, h: &mut Harness<S>) {
    h.move_to(from);
    h.press();
    for i in 1..=10 {
        h.move_to(from.lerp(to, i as f32 / 10.0));
        h.run(1.0 / 60.0);
    }
}

#[test]
fn a_card_is_dragged_to_another_pile() {
    let mut h = harness();
    let (from, to) = (h.get("Call Ada").rect.center(), pt(420.0, 300.0));
    carry(from, to, &mut h);
    h.run(0.3);
    h.screenshot("drag");
    h.settle();
    assert!(!h.is_animating(), "nothing is drawn while it is held still");
    h.release();
    h.settle();
    h.screenshot("drag-after");
    assert_eq!(h.state.done(), [2, 4]);
    assert!(h.state.cards.iter().all(|c| !c.opened), "it was dragged, not pressed");
    h.click(from);
    assert!(h.state.cards[2].opened, "a click still opens the card that is there now");
}

#[test]
fn escape_and_empty_places_send_it_back() {
    let mut h = harness();
    let from = h.get("Call Ada").rect.center();
    let before = h.render();
    for by_key in [true, false] {
        carry(from, if by_key { pt(420.0, 300.0) } else { pt(280.0, 5.0) }, &mut h);
        if by_key {
            h.key(NamedKey::Escape);
            h.run(0.1);
            h.screenshot("drag-back");
        }
        h.release();
        h.move_to(pt(280.0, 5.0));
        h.settle();
        assert_eq!(h.state.done(), [4]);
        assert!(h.render().data == before.data, "nothing is left behind");
    }
}

#[test]
fn a_card_that_is_let_go_at_home_stays_there() {
    let mut h = harness();
    let from = h.get("Call Ada").rect.center();
    carry(from, from + pt(12.0, 6.0), &mut h);
    h.release();
    h.settle();
    assert!(!h.state.cards[1].opened && h.state.done() == [4]);
}

#[test]
fn a_finger_drags_after_resting_and_scrolls_otherwise() {
    let mut h = harness();
    let (from, to) = (h.get("Call Ada").rect.center(), pt(420.0, 300.0));
    let touch = |h: &mut Harness<Board>, phase, pos| h.input(Input::Touch { id: 1, phase, pos });
    h.swipe(from, to, 0.3);
    h.settle();
    assert_eq!(h.state.done(), [4]);
    touch(&mut h, TouchPhase::Down, from);
    h.run(0.6);
    h.screenshot("drag-lifted");
    for i in 1..=10 {
        touch(&mut h, TouchPhase::Move, from.lerp(to, i as f32 / 10.0));
        h.run(1.0 / 60.0);
    }
    touch(&mut h, TouchPhase::Up, to);
    h.settle();
    assert_eq!(h.state.done(), [2, 4]);
}

#[derive(Clone, PartialEq)]
enum Place {
    All,
    List(usize),
}
struct Music {
    songs: Vec<u32>,
    selected: std::collections::HashSet<u32>,
    lists: [Vec<u32>; 2],
    place: Place,
    reorder: bool,
}
fn music() -> Music {
    Music {
        songs: (0..200).collect(),
        selected: Default::default(),
        lists: Default::default(),
        place: Place::All,
        reorder: false,
    }
}
fn player(app: &Music, _: &ViewCx) -> El<Music> {
    let song = |app: &Music, i: usize| {
        let id = app.songs[i];
        let dragged = move |app: &Music| {
            let all = app.songs.iter().copied().filter(|s| app.selected.contains(s));
            if app.selected.contains(&id) { all.collect() } else { vec![id] }
        };
        list_row(format!("Song {id}")).detail("3:12").draggable_with(dragged, |_, ids: &Vec<u32>| {
            label(icons::MUSIC, if ids.len() == 1 { "1 song".into() } else { format!("{} songs", ids.len()) }).el()
        })
    };
    let mut songs = lazy_list(app.songs.len(), song)
        .selection_by_key(|app: &Music, i| app.songs[i], bind!(app.selected))
        .label("Songs");
    if app.reorder {
        songs = songs.on_reorder(|app: &mut Music, r, _| r.apply(&mut app.songs));
    }
    let lists = ["Morning", "Evening"];
    let items = lists
        .iter()
        .enumerate()
        .map(|(i, name)| sidebar_item(Place::List(i), *name).icon(icons::LIST_MUSIC).badge(app.lists[i].len() as u32));
    let sections = [
        sidebar_section("", [sidebar_item(Place::All, "All songs").icon(icons::MUSIC)]),
        sidebar_section("Lists", items),
    ];
    let side = sidebar(sections, bind!(app.place)).on_drop_if(
        |_: &Music, place, _: &Vec<u32>| *place != Place::All,
        |app, place, ids, _| {
            if let Place::List(i) = place {
                app.lists[i].extend(ids);
            }
        },
    );
    split_view(side, songs).el()
}

#[test]
fn the_selected_rows_go_to_a_sidebar_entry() {
    for (name, rtl, dark) in [("music", false, false), ("music-rtl", true, true)] {
        let mut h = Harness::with_size(music(), 760.0, 420.0, player).scale(2.0);
        if rtl {
            h.settings(Settings { direction: Some(LayoutDirection::RightToLeft), ..Default::default() });
        }
        if dark {
            h.set_appearance(Appearance::Dark);
        }
        h.settle();
        h.click_label("Song 2");
        h.input(Input::Modifiers(Modifiers::SHIFT));
        h.click_label("Song 4");
        h.input(Input::Modifiers(Modifiers::NONE));
        let from = h.get("Song 3").rect.center();
        let evening = h.get("Evening").rect.center();
        carry(from, h.get("All songs").rect.center(), &mut h);
        h.run(0.3);
        h.screenshot(&format!("drag-{name}-no"));
        h.move_to(evening);
        h.run(0.3);
        h.screenshot(&format!("drag-{name}"));
        h.release();
        h.settle();
        assert_eq!(h.state.lists, [vec![], vec![2, 3, 4]]);
        assert_eq!(h.state.selected.len(), 3, "the selection stays");
        // A row that is not selected becomes so when it is pressed.
        carry(h.get("Song 1").rect.center(), h.get("Morning").rect.center(), &mut h);
        h.release();
        assert_eq!(h.state.lists[0], [1]);
    }
}

#[test]
fn a_list_that_can_be_reordered_lets_rows_leave() {
    let mut h = Harness::with_size(Music { reorder: true, ..music() }, 760.0, 420.0, player).scale(2.0);
    h.settle();
    let row = |h: &Harness<Music>, i| h.get(&format!("Song {i}")).rect.center();
    carry(row(&h, 1), row(&h, 3), &mut h);
    h.release();
    h.settle();
    assert_eq!(h.state.songs[..4], [0, 2, 3, 1], "inside, it is moved");
    carry(row(&h, 2), h.get("Morning").rect.center(), &mut h);
    h.run(0.2);
    h.screenshot("drag-out-of-order");
    h.release();
    h.settle();
    assert_eq!((h.state.songs[..4].to_vec(), &h.state.lists[0]), (vec![0, 2, 3, 1], &vec![2]));
}

#[test]
fn lists_scroll_while_something_is_held_near_their_edge() {
    let view = |app: &Music, _: &ViewCx| {
        let row = |app: &Music, i: usize| {
            let to = app.songs[i];
            list_row(format!("Song {to}")).draggable(to).on_drop(move |app: &mut Music, id: u32, _| {
                app.lists[0] = vec![id, to];
            })
        };
        lazy_list(app.songs.len(), row).el()
    };
    let mut h = Harness::with_size(music(), 300.0, 400.0, view).scale(2.0);
    h.settle();
    carry(h.get("Song 2").rect.center(), pt(150.0, 390.0), &mut h);
    h.run(2.0);
    h.screenshot("drag-scrolls");
    assert!(!h.exists("Song 2"), "the row itself is long gone");
    let below = h.nodes().into_iter().find(|n| n.rect.contains(pt(150.0, 390.0)) && n.label.starts_with("Song"));
    h.release();
    let to = h.state.lists[0][1];
    assert_eq!((h.state.lists[0][0], format!("Song {to}")), (2, below.unwrap().label));
    assert!(to > 20);
    h.settle();
    assert!(!h.is_animating());
}

#[test]
fn a_view_takes_only_what_it_wants() {
    let view = |app: &(Option<u8>, Option<u8>), _: &ViewCx| {
        let inner = text("Even")
            .padding(20.0)
            .on_drop_if(|_: &_, n: &u8| n.is_multiple_of(2), |app: &mut (_, _), n, _| app.0 = Some(n));
        let outer = inner.padding(40.0).on_drop(|app: &mut (Option<u8>, Option<u8>), n: u8, _| app.1 = Some(n));
        column((text("One").draggable(1u8), text("Two").draggable(2u8), text("Text").draggable("no number"), outer))
            .disabled(*app == (Some(9), None))
    };
    let mut h = Harness::with_size((None, None), 300.0, 400.0, view);
    for (what, want) in [("One", (None, Some(1))), ("Two", (Some(2), None)), ("Text", (None, None))] {
        h.update(|app| *app = (None, None));
        carry(h.get(what).rect.center(), h.get("Even").rect.center(), &mut h);
        h.release();
        h.settle();
        assert_eq!(h.state, want, "{what}");
    }
    h.update(|app| *app = (Some(9), None));
    carry(h.get("One").rect.center(), h.get("Even").rect.center(), &mut h);
    h.release();
    assert_eq!(h.state, (Some(9), None), "nothing happens in what is disabled");
}

#[test]
fn a_control_inside_keeps_the_pointer() {
    let mut h = Harness::with_size((0.0, false), 300.0, 200.0, |app: &(f32, bool), _| {
        let level = Binding::new(app.0, |app: &mut (f32, bool), v, _| app.0 = v);
        column((
            card(slider(0.0..=1.0, level).label("Level")).draggable(()),
            text("Here").padding(20.0).on_drop(|app: &mut (f32, bool), (), _| app.1 = true),
        ))
        .el()
    });
    let from = h.get("Level").rect.center();
    carry(from, h.get("Here").rect.center(), &mut h);
    h.release();
    assert!(!h.state.1 && h.state.0 != 0.0);
}

#[test]
fn a_board_scrolls_sideways_and_in_any_direction() {
    let view = |_: &Vec<(u32, u32)>, _: &ViewCx| {
        let pile = |i: u32| {
            let cards = (0..20).map(|n| card(text(format!("Card {i}.{n}"))).draggable(i * 100 + n)).collect::<Vec<_>>();
            column((text(format!("Pile {i}")), scroll(column(cards).gap(8.0)).flex(1.0)))
                .width(180.0)
                .on_drop(move |app: &mut Vec<(u32, u32)>, card: u32, _| app.push((card, i)))
        };
        scroll(row((0..8).map(pile).collect::<Vec<_>>()).gap(12.0)).horizontal().el()
    };
    let mut h = Harness::with_size(Vec::new(), 500.0, 400.0, view);
    h.settle();
    let from = h.get("Card 0.1").rect.center();
    carry(from, pt(490.0, 200.0), &mut h);
    h.run(4.0);
    h.release();
    h.settle();
    assert_eq!(h.state, [(1, 7)], "it went to the last pile");
    let from = h.get("Card 7.1").rect.center();
    carry(from, pt(10.0, 200.0), &mut h);
    h.run(4.0);
    h.release();
    h.settle();
    assert_eq!(h.state[1], (701, 0), "and back to the first");
}

#[test]
fn what_is_carried_can_vanish() {
    let mut h = harness();
    let from = h.get("Call Ada").rect.center();
    carry(from, pt(420.0, 300.0), &mut h);
    h.update(|app| app.cards.retain(|c| c.id != 2));
    h.run(0.1);
    h.key(NamedKey::Escape);
    h.release();
    h.settle();
    assert!(!h.is_animating());
    // The window loses the pointer in the middle of it.
    let from = h.get("Book a train").rect.center();
    carry(from, pt(420.0, 300.0), &mut h);
    h.input(Input::WindowActive(false));
    h.release();
    h.settle();
    assert_eq!(h.state.done(), [4]);
    carry(from, pt(420.0, 300.0), &mut h);
    h.press();
    h.release();
    h.settle();
    assert!(h.state.done() == [4] && !h.is_animating());
}

#[test]
fn a_finger_that_only_rests_gets_the_menu() {
    let mut h = Harness::with_size((), 300.0, 200.0, |_: &(), _| {
        let photo = card(text("Photo")).draggable(1u8);
        photo.context_menu(menu([menu_item("Move to album")])).el()
    });
    h.settle();
    let at = h.get("Photo").rect.center();
    h.input(Input::Touch { id: 1, phase: TouchPhase::Down, pos: at });
    h.run(0.7);
    assert!(!h.exists("Move to album"));
    h.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: at });
    h.settle();
    assert!(h.exists("Move to album"));
}

#[test]
fn rows_with_swipe_actions_can_be_dragged() {
    let view = |app: &Music, _: &ViewCx| {
        let row = |app: &Music, i: usize| list_row(format!("Song {}", app.songs[i])).draggable(app.songs[i]);
        let delete = |_: &Music, _| vec![swipe_action(icons::TRASH, "Delete").on_press(|_: &mut Music, _| {})];
        let songs = lazy_list(app.songs.len(), row).swipe_actions(delete);
        let to = text("Here").padding(30.0).on_drop(|app: &mut Music, id: u32, _| app.lists[0].push(id));
        column((songs.flex(1.0), to)).el()
    };
    let mut h = Harness::with_size(music(), 300.0, 400.0, view);
    h.settle();
    let (from, to) = (h.get("Song 2").rect.center(), h.get("Here").rect.center());
    carry(from, to, &mut h);
    h.release();
    assert_eq!(h.state.lists[0], [2]);
    // A finger that moves at once swipes.
    h.settle();
    h.swipe(from, from - pt(90.0, 0.0), 0.3);
    h.settle();
    let row = h.nodes().into_iter().find(|n| n.role == Role::ListItem && n.label == "Song 2").unwrap();
    assert!(row.rect.x < -30.0, "it stays open");
    assert_eq!(h.state.lists[0], [2]);
}

#[test]
fn a_column_takes_things_between_its_children() {
    let view = |tasks: &Vec<&'static str>, cx: &ViewCx| {
        let cards = tasks.iter().map(|t| card(text(*t)).draggable(*t).key(*t));
        let cards = column(cards.collect::<Vec<_>>()).gap(8.0).items(Align::Stretch).padding(14.0);
        let list = cards.background(cx.theme.colors.tertiary_fill, 24.0).on_drop_between(
            |tasks: &mut Vec<&'static str>, t: &'static str, to, _| {
                tasks.retain(|other| *other != t);
                tasks.insert(to, t);
            },
        );
        column((list, text("New").draggable("New"))).gap(12.0).items(Align::Stretch).padding(20.0)
    };
    let mut h = Harness::with_size(vec!["One", "Two", "Three", "Four"], 300.0, 420.0, view).scale(2.0);
    h.settle();
    let middle = |h: &Harness<Vec<&'static str>>, label: &str| h.get(label).rect.center();
    let (one, three) = (middle(&h, "One"), middle(&h, "Three"));
    carry(one, three + pt(0.0, 6.0), &mut h);
    h.settle();
    h.screenshot("drag-between");
    h.release();
    h.settle();
    assert_eq!(h.state, ["Two", "Three", "One", "Four"]);
    let (four, top) = (middle(&h, "Four"), middle(&h, "Two") - pt(0.0, 20.0));
    carry(four, top, &mut h);
    h.release();
    h.settle();
    assert_eq!(h.state, ["Four", "Two", "Three", "One"]);
    // Next to where it was, nothing changes.
    let (two, below) = (middle(&h, "Two"), middle(&h, "Three") - pt(0.0, 8.0));
    carry(two, below, &mut h);
    h.release();
    h.settle();
    assert_eq!(h.state, ["Four", "Two", "Three", "One"]);
    // Something from elsewhere is counted in full.
    let (new, below) = (middle(&h, "New"), middle(&h, "One") + pt(0.0, 8.0));
    carry(new, below, &mut h);
    h.release();
    h.settle();
    assert_eq!(h.state, ["Four", "Two", "Three", "One", "New"]);
}
