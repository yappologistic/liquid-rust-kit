//! Every page has to survive being used at random.

#[path = "../../crates/liquid-rust/tests/monkey/mod.rs"]
mod monkey;

use gallery::{Gallery, Page, view};
use liquid_rust::*;

#[test]
fn nothing_breaks_a_page() {
    let runs: u64 = std::env::var("MONKEY").ok().and_then(|n| n.parse().ok()).unwrap_or(3);
    let first: u64 = std::env::var("MONKEY_FROM").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    std::thread::scope(|s| {
        for page in Page::ALL {
            s.spawn(move || {
                for seed in first..first + runs {
                    let mut app = Gallery::default();
                    app.page = page;
                    let mut h = Harness::with_size(app, 1120.0, 760.0, view);
                    if page == Page::Lists && seed % 2 == 1 {
                        h.click_label("Board");
                    }
                    monkey::play(&format!("{page:?}"), seed, 300, &mut h);
                    // The window can still be used.
                    if h.exists("Show sidebar") {
                        h.click_label("Show sidebar");
                    }
                    h.click_label("Text input");
                    h.settle();
                    assert!(h.state.page == Page::Text, "{page:?} with seed {seed} is stuck");
                }
            });
        }
    });
}
