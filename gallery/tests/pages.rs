//! Every page has to draw, come to rest and stay usable at desktop and phone sizes.

use gallery::{Gallery, Page, view};
use liquid_rust::accesskit::Role;
use liquid_rust::*;

fn open(page: Page, w: f32, h: f32) -> Harness<Gallery> {
    open_in(LayoutDirection::LeftToRight, page, w, h)
}
fn open_in(direction: LayoutDirection, page: Page, w: f32, h: f32) -> Harness<Gallery> {
    let mut app = Gallery::default();
    app.page = page;
    let mut h = Harness::with_size(app, w, h, view);
    // Spinners never come to rest otherwise.
    h.settings(Settings { reduce_motion: page == Page::Indicators, direction: Some(direction), ..Default::default() });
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

/// The buttons of the window, which stay where the system has them, with what has to make
/// room for them, and media controls.
const NOT_MIRRORED: [&str; 18] = [
    "Minimize",
    "Maximize",
    "Close",
    "Show sidebar",
    "Next wallpaper",
    "Show optics",
    "Previous",
    "Play",
    "Pause",
    "Next",
    // The parts of a date are read from left to right in English, whatever the window does.
    "Month",
    "Day",
    "Year",
    "Hour",
    "Minute",
    "AM or PM",
    // Neither do the words of an English text change places.
    "terms",
    "privacy notice",
];

/// A page in both directions, on which the same can be done.
struct Pair {
    width: f32,
    ltr: Harness<Gallery>,
    rtl: Harness<Gallery>,
}
impl Pair {
    fn new(page: Page, w: f32, h: f32) -> Self {
        let mut p =
            Pair { width: w, ltr: open(page, w, h), rtl: open_in(LayoutDirection::RightToLeft, page, w, h).scale(2.0) };
        p.both(|h| _ = h.settle());
        p
    }
    fn both(&mut self, mut f: impl FnMut(&mut Harness<Gallery>)) {
        f(&mut self.ltr);
        f(&mut self.rtl);
    }
    /// Everything has to be exactly on the other side.
    fn check(&mut self, name: &str) {
        self.rtl.screenshot(&format!("gallery-{}-rtl", name.to_lowercase().replace(' ', "-")));
        let nodes = |h: &Harness<Gallery>| -> Vec<_> {
            let own = |n: &Found| n.role != Role::Window && !NOT_MIRRORED.contains(&n.label.as_str());
            h.nodes().into_iter().filter(own).collect()
        };
        let (ltr, rtl) = (nodes(&self.ltr), nodes(&self.rtl));
        assert_eq!(ltr.len(), rtl.len(), "{name}");
        // The buttons of the window are above the sidebar in one of the two.
        let sidebar = ltr.iter().find(|n| n.label == "Sidebar").map_or(Rect::ZERO, |n| n.rect);
        for (a, b) in ltr.iter().zip(&rtl) {
            let (want, r) = (a.rect.mirrored(self.width), b.rect);
            let across = (want.x - r.x).abs().max((want.w - r.w).abs());
            let down = (want.y - r.y).abs().max((want.h - r.h).abs());
            assert!(
                across < 1.01 && (down < 1.01 || sidebar.contains(a.rect.center())),
                "{name}: {:?} {:?} {:?} is at {r:?} instead of {want:?}",
                b.role,
                b.label,
                b.value
            );
        }
    }
}

#[test]
fn pages_are_mirrored_in_right_to_left() {
    for page in Page::ALL {
        Pair::new(page, 1120.0, 760.0).check(&format!("{page:?} wide"));
        Pair::new(page, 390.0, 800.0).check(&format!("{page:?} narrow"));
    }
}

#[test]
fn what_opens_is_mirrored_in_right_to_left() {
    for (size, w, h) in [("wide", 1120.0, 760.0), ("narrow", 390.0, 800.0)] {
        for kind in ["List", "Grid", "Table", "Tree", "Board"] {
            let mut p = Pair::new(Page::Lists, w, h);
            p.both(|h| {
                h.click_label(kind);
                h.settle();
            });
            p.check(&format!("{kind} {size}"));
        }
        for opens in ["Arrange", "Commands", "New album", "Details", "Delete", "Move", "Delete photo"] {
            let mut p = Pair::new(Page::Overlays, w, h);
            p.both(|h| {
                for step in match opens {
                    "Arrange" => vec!["Arrange", "Export"],
                    "Delete photo" => vec!["Delete", "Delete photo"],
                    _ => vec![opens],
                } {
                    h.click_label(step);
                    h.settle();
                }
            });
            p.check(&format!("{opens} {size}"));
        }
        let mut p = Pair::new(Page::Pickers, w, h);
        p.both(|h| h.wheel(pt(w / 2.0, 500.0), -900.0));
        p.check(&format!("pickers below {size}"));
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

#[test]
fn the_direction_can_be_switched() {
    let mut h = open(Page::Settings, 1120.0, 760.0);
    h.settle();
    let left = h.get("Sidebar").rect;
    let turn = |h: &mut Harness<Gallery>| {
        // The caption next to it has the same words.
        let on = |n: &Found| n.role == Role::Switch && n.label == "Right to left";
        let switch = h.nodes().into_iter().find(on).unwrap();
        h.click(switch.rect.center());
        h.settle();
    };
    turn(&mut h);
    assert_eq!(h.get("Sidebar").rect.x, 1120.0 - left.right());
    turn(&mut h);
    assert_eq!(h.get("Sidebar").rect, left);
}

#[test]
fn everything_has_a_name_and_the_tab_key_gets_to_all_of_it() {
    for page in Page::ALL {
        let mut h = open(page, 1120.0, 760.0);
        let nameless: Vec<_> = h.nodes().into_iter().filter(|n| does_something(n) && n.label.is_empty()).collect();
        assert!(nameless.is_empty(), "{page:?}: {nameless:?}");

        let mut seen = Vec::new();
        for _ in 0..80 {
            h.key(NamedKey::Tab);
            h.settle();
            let f = h.focused().unwrap_or_else(|| panic!("{page:?}: lost after {seen:?}"));
            seen.push(f.label);
        }
        for n in h.nodes().iter().filter(|n| n.node.supports_action(accesskit::Action::Focus)) {
            // Of the choices in a group, only the chosen one is a stop.
            assert!(seen.contains(&n.label), "{page:?}: {:?} {:?} is out of reach", n.role, n.label);
        }
    }
}
fn does_something(n: &Found) -> bool {
    use accesskit::Action::*;
    n.role != Role::ScrollView && [Click, Focus, Increment, SetValue].iter().any(|a| n.node.supports_action(*a))
}

#[test]
fn the_palette_leads_to_every_page() {
    let mut h = open(Page::Glass, 1120.0, 760.0).scale(2.0);
    h.shortcut("cmd+k");
    h.settle();
    h.screenshot("gallery-palette");
    h.type_text("lists");
    h.key(NamedKey::Enter);
    h.settle();
    assert!(h.state.page == Page::Lists);
    h.shortcut("cmd+k");
    h.type_text("dark");
    h.settle();
    h.screenshot("gallery-palette-typed");
    h.key(NamedKey::Enter);
    h.shortcut("cmd+k");
    h.settle();
    h.screenshot("gallery-palette-dark");
}

#[test]
fn a_card_is_dragged_across_the_board() {
    for (size, w, h) in [("wide", 1120.0, 760.0), ("narrow", 390.0, 800.0)] {
        for dark in [false, true] {
            let mut h = open(Page::Lists, w, h).scale(2.0);
            if dark {
                h = h.dark();
            }
            h.click_label("Board");
            h.settle();
            let (from, to) = (h.get("Concert").rect.center(), h.get("Night train").rect.center());
            h.move_to(from);
            h.press();
            for i in 1..=10 {
                h.move_to(from.lerp(to + pt(-20.0, 230.0), i as f32 / 10.0));
                h.run(1.0 / 60.0);
            }
            h.run(0.2);
            h.screenshot(&format!("gallery-board-{size}-{}", if dark { "dark" } else { "light" }));
            h.release();
            h.settle();
            assert!((h.get("Concert").rect.x - h.get("Night train").rect.x).abs() < 40.0);
        }
    }
}

#[test]
fn a_card_is_put_where_it_is_dropped() {
    let mut h = open(Page::Lists, 1120.0, 760.0).scale(2.0);
    h.click_label("Board");
    h.settle();
    let y = |h: &Harness<Gallery>, card: &str| h.get(card).rect.y;
    let (from, to) = (h.get("Museum").rect.center(), h.get("Cooking class").rect.center() - pt(0.0, 12.0));
    h.move_to(from);
    h.press();
    for i in 1..=10 {
        h.move_to(from.lerp(to, i as f32 / 10.0));
        h.run(1.0 / 60.0);
    }
    h.settle();
    h.screenshot("gallery-board-between");
    h.release();
    h.settle();
    assert!(y(&h, "Night train") < y(&h, "Museum") && y(&h, "Museum") < y(&h, "Cooking class"));
    // The same from the menu, and back.
    h.right_click(h.get("Museum").rect.center());
    h.settle();
    h.click_label("Down");
    h.settle();
    assert!(y(&h, "Museum") > y(&h, "Cooking class"));
    h.shortcut("cmd+z");
    h.shortcut("cmd+z");
    h.settle();
    assert!(h.get("Museum").rect.x > h.get("Night train").rect.right());
}

#[test]
fn photos_are_sorted_out_without_a_mouse() {
    let mut h = open(Page::Overlays, 1120.0, 760.0);
    h.click_label("New album");
    h.settle();
    h.type_text("Alps");
    h.key(NamedKey::Enter);
    h.settle();
    h.click_label("Slow light");
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::Space);
    h.click_label("Move");
    h.settle();
    h.click_label("To Alps");
    h.settle();
    h.click_label("Details");
    h.settle();
    assert!(h.exists("Alps"));
    h.key(NamedKey::Escape);
    h.settle();
    h.key(NamedKey::Delete);
    h.settle();
    h.click_label("Delete photo");
    h.settle();
    assert!(!h.exists("Blue hour"));
    h.shortcut("cmd+z");
    h.settle();
    assert!(h.exists("Blue hour"));
}

#[test]
fn delete_is_about_the_photo_with_the_focus() {
    let mut h = open(Page::Overlays, 1120.0, 760.0);
    h.click_label("Slow light");
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::Delete);
    h.settle();
    assert!(h.exists("Delete “Blue hour”?"), "not about the one that was chosen before");
}

/// With this setting glass is solid, which would hide the words and the hearts.
#[test]
fn pages_can_be_read_without_transparency() {
    let solid = |page| {
        let mut h = open(page, 1120.0, 760.0);
        h.settings(Settings { reduce_transparency: true, reduce_motion: true, ..Default::default() });
        h.settle();
        h
    };
    let white = |h: &mut Harness<Gallery>, r: Rect| {
        let p = h.render();
        let all = (r.x as u32..r.right() as u32).flat_map(|x| (r.y as u32..r.bottom() as u32).map(move |y| (x, y)));
        all.filter(|(x, y)| p.get(*x, *y)[..3].iter().all(|c| *c > 235)).count()
    };

    let mut h = solid(Page::Glass);
    assert!(h.exists("Glass is solid because transparency is reduced."));
    let words = rect(400.0, 130.0, 560.0, 270.0);
    let before = white(&mut h, words);
    assert!(before > 20_000, "{before}");
    h.drag(pt(420.0, 210.0), pt(420.0, 640.0));
    h.settle();
    let after = white(&mut h, words);
    assert!(before.abs_diff(after) * 50 < before, "the words had {before} white pixels and then {after}");

    let mut h = solid(Page::Overlays);
    // In the corner of the second photo.
    let badge = rect(768.0, 160.0, 32.0, 32.0);
    let heart = white(&mut h, badge);
    assert!((40..300).contains(&heart), "{heart} white pixels");
}

#[test]
fn names_of_buttons_are_not_cut_off_on_a_phone() {
    let widths = |w: f32| {
        let mut h = open(Page::Overlays, w, 700.0);
        h.settle();
        ["Arrange", "Commands"].map(|name| h.get(name).rect.w)
    };
    let wide = widths(1120.0);
    for w in [320.0, 360.0, 390.0, 430.0, 479.0, 480.0, 600.0] {
        assert_eq!(widths(w), wide, "at {w}");
    }
}

/// Words next to a control keep to one line in the narrowest window.
#[test]
fn names_of_settings_are_not_cut_in_two() {
    let names = [
        (Page::Pickers, "Reminder"),
        (Page::Settings, "Reduce transparency"),
        (Page::Settings, "Formats"),
        (Page::Controls, "Price per night"),
    ];
    for (page, name) in names {
        let mut h = open(page, 320.0, 2400.0);
        h.settle();
        let of_text = |n: &Found| n.value.as_deref() == Some(name) && n.role == Role::Label;
        let text = h.nodes().into_iter().find(of_text).unwrap_or_else(|| panic!("{name} is not shown"));
        assert!(text.rect.h < 24.0, "{name:?} takes {:?}", text.rect);
    }
}

#[test]
fn lenses_drift_for_as_long_as_they_play() {
    let mut h = open(Page::Glass, 1120.0, 760.0);
    h.click_label("Play");
    // The rest of the page comes to rest nevertheless.
    h.settle();
    assert!(h.is_animating());
    h.click_label("Pause");
    h.settle();
    assert!(!h.is_animating());
}
