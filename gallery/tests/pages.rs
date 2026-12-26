//! Every page has to draw, come to rest and stay usable at desktop and phone sizes.

use gallery::{Gallery, Page, view};
use liquid_rust::*;

fn open(page: Page, w: f32, h: f32) -> Harness<Gallery> {
    let mut app = Gallery::default();
    app.page = page;
    Harness::with_size(app, w, h, view)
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
    let mut h = open(Page::Glass, 1120.0, 760.0);
    for page in Page::ALL {
        h.click_label(page.title());
        assert_eq!(h.state.page, page);
    }
}
