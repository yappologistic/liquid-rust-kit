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
            h.settings(Settings { direction: LayoutDirection::RightToLeft, ..Default::default() });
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
