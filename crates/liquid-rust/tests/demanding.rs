//! Interfaces like those of real apps, used at random while the app changes its state at the
//! worst moments.

use liquid_rust::*;

#[path = "monkey/apps.rs"]
mod apps;
mod monkey;

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}
/// `MONKEY` sets the number of runs, `MONKEY_FROM` the seed of the first one.
fn play<S: Clone + std::fmt::Debug + Default + 'static>(
    name: &str,
    view: fn(&S, &ViewCx) -> El<S>,
    shake: fn(&mut monkey::Rng, &mut S),
) {
    for seed in number("MONKEY_FROM", 0)..number("MONKEY_FROM", 0) + number("MONKEY", 4) {
        let mut h = Harness::with_size(S::default(), 1000.0, 700.0, view);
        monkey::play_with(name, seed, 300, &mut h, shake, monkey::compare_with_unused);
    }
}

#[test]
fn a_file_manager_survives() {
    play("manager", apps::manager, apps::shake_manager);
}
#[test]
fn a_conversation_survives() {
    play("chat", apps::chat, apps::shake_chat);
}
#[test]
fn preferences_survive() {
    play("preferences", apps::preferences, apps::shake_preferences);
}
#[test]
fn a_dashboard_survives() {
    play("dashboard", apps::dashboard, apps::shake_dashboard);
}
#[test]
fn a_board_survives() {
    // Text that is selected is not what the app knows, so it is not compared with an unused one.
    for seed in number("MONKEY_FROM", 0)..number("MONKEY_FROM", 0) + number("MONKEY", 4) {
        let mut h = Harness::with_size(apps::Board::default(), 1000.0, 700.0, apps::board);
        monkey::play_with("board", seed, 300, &mut h, apps::shake_board, |_| {});
    }
}
