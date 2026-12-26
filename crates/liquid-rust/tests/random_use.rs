//! The example apps have to survive being used at random, in both directions of writing.

use liquid_rust::*;

#[allow(dead_code)]
#[path = "../examples/controls.rs"]
mod controls;
#[allow(dead_code)]
#[path = "../examples/expenses.rs"]
mod expenses;
#[allow(dead_code)]
#[path = "../examples/files.rs"]
mod files;
#[allow(dead_code)]
#[path = "../examples/mail.rs"]
mod mail;
mod monkey;
#[allow(dead_code)]
#[path = "../examples/navigation.rs"]
mod navigation;
#[allow(dead_code)]
#[path = "../examples/notes.rs"]
mod notes;
#[allow(dead_code)]
#[path = "../examples/overlays.rs"]
mod overlays;
#[allow(dead_code)]
mod planner;

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}
/// `MONKEY` sets the number of runs, `MONKEY_FROM` the seed of the first one.
fn play<S: 'static>(name: &str, state: impl Fn() -> S, view: fn(&S, &ViewCx) -> El<S>) {
    for seed in number("MONKEY_FROM", 0)..number("MONKEY_FROM", 0) + number("MONKEY", 4) {
        let mut h = Harness::with_size(state(), 1000.0, 700.0, view);
        if seed % 2 == 1 {
            h.settings(Settings { direction: Some(LayoutDirection::RightToLeft), ..Default::default() });
        }
        monkey::play(name, seed, 300, &mut h);
    }
}

#[test]
fn nothing_breaks_the_controls() {
    play("controls", Default::default, controls::view);
}
#[test]
fn nothing_breaks_the_expenses() {
    let today = Date::new(2027, 3, 18).unwrap();
    play("expenses", move || expenses::Book::new(today, expenses::samples(today)), expenses::view);
}
#[test]
fn nothing_breaks_the_files() {
    play("files", Default::default, files::view);
}
#[test]
fn nothing_breaks_the_mail() {
    play("mail", Default::default, mail::view);
}
#[test]
fn nothing_breaks_the_navigation() {
    play("navigation", Default::default, navigation::view);
}
#[test]
fn nothing_breaks_the_notes() {
    play("notes", Default::default, notes::view);
}
#[test]
fn nothing_breaks_the_overlays() {
    play("overlays", Default::default, overlays::view);
}
#[test]
fn nothing_breaks_the_planner() {
    play("planner", || planner::Planner::new(Date::new(2027, 3, 18).unwrap()), planner::view);
}

/// Lists with everything that the examples do not use.
#[derive(Default)]
struct Lists {
    path: Vec<u32>,
    items: Vec<u32>,
    chosen: std::collections::HashSet<u32>,
    open: std::collections::HashSet<u32>,
    branch: Option<u32>,
    loading: bool,
    sort: Option<TableSort>,
    order: Vec<usize>,
}
fn lists(app: &Lists, _: &ViewCx) -> El<Lists> {
    let name = |i: u32| format!("{} {i}", ["Ant", "bee", "Cat"][i as usize % 3]);
    let row = move |app: &Lists, i: usize| {
        let i = app.items[i];
        text(name(i)).height(24.0 + (i * 37 % 50) as f32)
    };
    let list = lazy_list(app.items.len(), row)
        .row_key(|app: &Lists, i| app.items[i])
        .selection_by_key(|app: &Lists, i| app.items[i], bind!(app.chosen))
        .type_to_select(move |app, i| name(app.items[i]))
        .section_title(|app, i| format!("Section {}", app.items[i] / 8))
        .on_activate(|app, i, _| app.path.push(app.items[i]))
        .on_delete(|app, _| app.items.retain(|i| !app.chosen.contains(i)))
        .swipe_actions(|_, i| {
            let delete = move |app: &mut Lists, _: &mut Cx| {
                app.items.remove(i);
            };
            vec![swipe_action(icons::TRASH, "Delete").on_press(delete)]
        });
    let root = list_page("Things", list).on_refresh(app.loading, |app, cx| {
        app.loading = true;
        cx.after(0.7, |app: &mut Lists, _| {
            app.loading = false;
            let next = app.items.iter().max().map_or(0, |i| i + 1);
            app.items.splice(0..0, next..next + 7);
        });
    });
    navigation_stack(bind!(app.path), root, |n| {
        if n % 3 == 0 {
            let talk = lazy_list(app.items.len(), row).row_key(|app: &Lists, i| app.items[i]).starts_at_end();
            let talk = talk.on_start_reached(|app, _| {
                let next = app.items.iter().max().map_or(0, |i| i + 1);
                app.items.splice(0..0, next..next + if next < 600 { 9 } else { 0 });
            });
            return list_page("Talk", talk).pinned(button("Say").on_press(|app: &mut Lists, _| {
                app.items.push(app.items.iter().max().map_or(0, |i| i + 1));
            }));
        }
        if n % 5 == 0 {
            let columns = (1..7).map(|c| {
                let cell = move |app: &Lists, i: usize| text((app.items[i] * c).to_string());
                table_column(format!("Times {c}"), cell).min_width(70.0).sortable()
            });
            let table = table(columns, app.items.len()).row_key(|app: &Lists, i| app.items[i]);
            return fixed_page("Sums", table.sort(bind!(app.sort)).order(bind!(app.order)));
        }
        if n % 2 == 0 {
            return scroll_page("Short", text("Nothing to scroll")).on_refresh(false, |_, _| {});
        }
        let tree =
            outline(vec![1, 2, 3], |_: &Lists, i| (i * 10..i * 10 + 4).filter(|_| *i < 100).collect::<Vec<_>>(), {
                move |_: &Lists, i: &u32| name(*i)
            });
        let tree = tree.expanded(bind!(app.open)).selection(bind!(app.branch));
        fixed_page("Tree", tree.type_to_select(move |_, i| name(*i)))
    })
    .el()
}
#[test]
fn nothing_breaks_lists() {
    play("lists", || Lists { items: (0..200).collect(), ..Lists::default() }, lists);
}
