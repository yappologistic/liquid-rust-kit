//! Every page has to draw, come to rest and stay usable at desktop and phone sizes.

use gallery::{Gallery, Page, view};
use liquid_rust::*;

fn open(page: Page, w: f32, h: f32) -> Harness<Gallery> {
    let mut app = Gallery::default();
    app.page = page;
    let mut h = Harness::with_size(app, w, h, view);
    // Spinners never come to rest otherwise.
    h.settings(Settings { reduce_motion: page == Page::Indicators, ..Default::default() });
    h
}

#[test]
fn pages_look_right() {
    for page in Page::ALL {
        for (size, w, h) in [("wide", 1120.0, 760.0), ("narrow", 390.0, 800.0)] {
            for dark in [false, true] {
                let mut h = open(page, w, h).scale(2.0);
                if dark {
                    h = h.dark();
                }
                h.settle();
                let name = format!("{page:?}-{size}-{}", if dark { "dark" } else { "light" });
                h.screenshot(&format!("gallery-{}", name.to_lowercase()));
            }
        }
    }
}

#[test]
fn the_sidebar_leads_to_every_page() {
    let mut h = open(Page::Indicators, 1120.0, 760.0);
    for page in Page::ALL {
        h.click_label(page.title());
        h.run(0.5);
        assert_eq!(h.state.page, page);
    }
}

#[test]
fn a_narrow_window_has_a_button_for_the_sidebar() {
    let mut h = open(Page::Controls, 390.0, 800.0);
    h.settle();
    h.click_label("Show sidebar");
    h.click_label("Pickers");
    h.settle();
    assert_eq!(h.state.page, Page::Pickers);
    h.click_label("Show sidebar");
    h.screenshot("gallery-drawer");
    assert!(h.exists("Appearance"));
}

#[test]
fn the_accent_colour_can_be_chosen_by_keyboard() {
    let mut h = open(Page::Settings, 1120.0, 760.0);
    let pink = |h: &Harness<Gallery>| h.focused().is_some_and(|f| f.label == "Pink");
    for _ in 0..20 {
        if !pink(&h) {
            h.key(NamedKey::Tab);
        }
    }
    assert!(pink(&h));
}
