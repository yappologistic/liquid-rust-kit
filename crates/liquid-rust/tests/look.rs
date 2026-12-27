//! What controls look like, as far as it can be measured in their pictures.

use liquid_rust::*;

struct S {
    pick: usize,
    v: f32,
    n: i32,
    text: String,
    date: Date,
    open: bool,
}
const K: f32 = 2.0;

fn harness(view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    let s = S { pick: 0, v: 0.5, n: 1, text: String::new(), date: Date::new(2027, 3, 18).unwrap(), open: false };
    let mut h = Harness::with_size(s, 800.0, 200.0, view).scale(K);
    h.settings(Settings { reduce_motion: true, ..Default::default() });
    h
}
/// The colour at a point given in logical pixels.
fn color(p: &Pixels, at: Point) -> Color {
    let [r, g, b, _] = p.get((at.x * K) as u32, (at.y * K) as u32);
    Color::hex(u32::from_be_bytes([0, r, g, b]))
}
fn on_white(v: impl View<S>) -> El<S> {
    v.padding(20.0).position_in(Align::Start, Align::Start).background(Color::WHITE, 0.0).el()
}
/// Colours on the way from one point to another, one for each device pixel.
fn along(p: &Pixels, from: Point, to: Point) -> Vec<Color> {
    let n = ((to - from).length() * K) as usize;
    (0..n).map(|i| color(p, from + (to - from) * (i as f32 / n as f32))).collect()
}
fn close(a: Color, b: Color) -> bool {
    a.contrast(b) < 1.02
}

#[test]
fn a_white_knob_has_an_edge_on_a_white_card() {
    let mut h = harness(|s, _| on_white(slider(0.0..=1.0, bind!(s.v)).label("V").width(200.0)));
    let r = h.get("V").rect;
    let p = h.render();
    let c = r.center();
    let down = along(&p, c, pt(c.x, r.bottom() + 6.0));
    let darkest = down.iter().map(|x| x.contrast(Color::WHITE)).fold(1.0, f32::max);
    assert!(darkest > 1.5, "{darkest}");
}

#[test]
fn white_glass_on_white_shows_the_pointer_and_the_press() {
    let mut h = harness(|_, _| on_white(button("Glass")));
    let r = h.get("Glass").rect;
    let at = pt(r.x + 9.0, r.center().y);
    let rest = color(&h.render(), at);
    h.move_to(at);
    h.settle();
    let hovered = color(&h.render(), at);
    h.press();
    h.settle();
    let pressed = color(&h.render(), at);
    assert!(rest.contrast(hovered) > 1.02 && hovered.contrast(pressed) > 1.05, "{rest:?} {hovered:?} {pressed:?}");
}

#[test]
fn labels_of_prominent_buttons_can_be_read_with_every_accent() {
    for dark in [false, true] {
        let theme = if dark { Theme::dark() } else { Theme::light() };
        let k = theme.colors;
        for accent in [k.blue, k.red, k.orange, k.yellow, k.green, k.teal, k.pink, k.purple, k.gray] {
            let mut h = harness(|_, _| button("Go").prominent().position_in(Align::Center, Align::Center).el());
            if dark {
                h = h.dark();
            }
            h.settings(Settings { accent: Some(accent), reduce_motion: true, ..Default::default() });
            let r = h.get("Go").rect;
            let p = h.render();
            let glass = color(&p, pt(r.x + 9.0, r.center().y));
            let ink = along(&p, pt(r.x + 9.0, r.center().y), pt(r.right() - 9.0, r.center().y));
            let best = ink.iter().map(|c| c.contrast(glass)).fold(1.0, f32::max);
            assert!(best > 4.5, "{best} on {glass:?}, dark: {dark}");
        }
    }
}

#[test]
fn the_rim_of_coloured_glass_keeps_its_colour() {
    let mut h = harness(|_, _| on_white(button("Go").prominent()));
    let r = h.get("Go").rect;
    let p = h.render();
    let x = r.x + r.h / 2.0;
    let hue = |c: Color| c.to_hsv().0;
    let inside = hue(color(&p, pt(x, r.center().y + 9.0)));
    for c in along(&p, pt(x, r.y + 0.6), pt(x, r.y + 6.0)) {
        assert!((hue(c) - inside).abs() < 6.0, "{c:?} is not a lighter {inside}");
    }
}

#[test]
fn controls_in_a_row_are_equally_high_in_every_size() {
    for cs in [ControlSize::Small, ControlSize::Regular, ControlSize::Large, ControlSize::ExtraLarge] {
        let h = harness(move |s, _| {
            row((
                button("Button"),
                picker([(0, "Picker")], bind!(s.pick)).label("Sort"),
                stepper(0..=9, bind!(s.n)).label("Number"),
                text_field(bind!(s.text)).label("Field").width(100.0),
                date_picker(bind!(s.date)).label("Date"),
                segmented([(0, "One")], bind!(s.pick)).label("Choice"),
            ))
            .control_size(cs)
            .el()
        });
        for name in ["Button", "Sort", "Number", "Field", "Date", "Choice"] {
            assert_eq!(h.get(name).rect.h, cs.height(), "{name} {cs:?}");
        }
    }
}

#[test]
fn pickers_are_as_round_as_buttons() {
    let mut h = harness(|s, _| {
        let sort = picker([(0, "Newest")], bind!(s.pick)).label("Sort");
        on_white(column((button("Newest").bordered().fill_width(), sort)).gap(10.0).items(Align::Stretch))
    });
    let (a, b) = (h.get("Newest").rect, h.get("Sort").rect);
    let p = h.render();
    let corner = |r: Rect| along(&p, r.origin(), pt(r.x + r.h / 4.0, r.y + r.h / 4.0));
    for (x, y) in corner(a).into_iter().zip(corner(b)) {
        assert!(close(x, y), "{x:?} next to {y:?}");
    }
}

#[test]
fn a_menu_button_stays_where_it_is_while_its_menu_is_open() {
    let mut h = harness(|_, _| on_white(menu_button("More", menu([menu_item("One").on_select(|_: &mut S, _| {})]))));
    let at = |h: &Harness<S>| h.drawn().iter().find(|d| d.kind == "text").map(|d| d.rect);
    let rest = at(&h).unwrap();
    let r = h.get("More").rect;
    h.click(pt(r.right() - 4.0, r.bottom() - 4.0));
    h.settle();
    assert!(h.exists("One"));
    // It may grow a little, but not move to a side.
    assert!((at(&h).unwrap().center() - rest.center()).length() < 0.2, "{:?} after {rest:?}", at(&h));
}

#[test]
fn the_bump_of_a_popover_is_part_of_its_glass() {
    for dark in [false, true] {
        let mut h = harness(|s, _| {
            let b = button("Info").popover(s.open, |s: &mut S, _| s.open = false, || spacer().size(160.0, 60.0));
            b.padding(20.0).position_in(Align::Center, Align::Start).el()
        });
        if dark {
            h = h.dark();
        }
        let r = h.get("Info").rect;
        h.update(|s| s.open = true);
        h.settle();
        let p = h.render();
        // Below the bright line of the edge there is nothing but the panel.
        let (x, y) = (r.center().x, r.bottom() + 11.0);
        for from in [y - 1.5, y + 2.0, y + 6.0, y + 10.0] {
            for w in along(&p, pt(x, from), pt(x, from + 4.0)).windows(2) {
                assert!(w[0].contrast(w[1]) < 1.03, "{:?} next to {:?}, dark: {dark}", w[0], w[1]);
            }
        }
    }
}

/// Follows the last glass drawn while it appears and goes away.
fn labels_follow_their_glass<T>(mut h: Harness<T>, open: impl Fn(&mut Harness<T>), close: impl Fn(&mut Harness<T>)) {
    let count = |h: &Harness<T>| h.drawn().iter().filter(|d| d.kind == "glass").count();
    let before = count(&h);
    let mut most = 0f32;
    let mut film = |h: &mut Harness<T>| {
        for _ in 0..40 {
            h.step(1.0 / 60.0);
            if count(h) == before {
                continue;
            }
            let drawn = h.drawn();
            let at = drawn.iter().rposition(|d| d.kind == "glass").unwrap();
            let glass = drawn[at].alpha;
            let label = drawn[at..].iter().filter(|d| d.kind == "text").map(|d| d.alpha).fold(0.0, f32::max);
            assert!(label < 0.02 || glass > 0.3, "text at {label} on glass at {glass}");
            most = most.max(label);
        }
    };
    open(&mut h);
    film(&mut h);
    close(&mut h);
    film(&mut h);
    assert!(most > 0.9, "the labels were never seen");
}

#[test]
fn text_on_glass_is_seen_only_while_the_glass_hides_what_is_behind_it() {
    let menus = Harness::with_size((), 400.0, 300.0, |_, _| {
        let m = menu([menu_item("One").on_select(|_: &mut (), _| {})]);
        column((menu_button("More", m), text("Beneath the menu"))).gap(20.0).el()
    });
    labels_follow_their_glass(menus, |h| h.click_label("More"), |h| h.key(NamedKey::Escape));

    // Without motion, a drawer fades in where it is.
    let mut drawer = Harness::with_size((false,), 400.0, 300.0, |app: &(bool,), _| {
        split_view(text("Places"), text("Beneath the drawer")).shown(bind!(app.0)).el()
    });
    drawer.settings(Settings { reduce_motion: true, ..Default::default() });
    labels_follow_their_glass(drawer, |h| h.update(|app| app.0 = true), |h| h.update(|app| app.0 = false));
}

#[test]
fn increased_contrast_outlines_what_is_empty() {
    type View = fn(&S) -> El<S>;
    // How far down the empty part is, and the control.
    let bars: [(f32, View); 6] = [
        (0.9, |_| progress_bar(0.0).label("It").width(200.0)),
        (0.5, |_| progress_ring(0.0).label("It").size(60.0).el()),
        (0.5, |_| gauge(0.0..=1.0, 0.0).label("It").size(80.0).el()),
        (0.9, |_| gauge(0.0..=1.0, 0.0).label("It").linear().width(200.0)),
        (0.5, |s| slider(0.0..=1.0, bind!(s.v)).label("It").width(200.0)),
        (0.5, |s| text_field(bind!(s.text)).label("It").width(200.0)),
    ];
    for (i, (y, view)) in bars.into_iter().enumerate() {
        let mut h = harness(move |s, _| on_white(view(s)));
        h.settings(Settings { increase_contrast: true, reduce_motion: true, ..Default::default() });
        let r = h.get("It").rect;
        let y = r.y + r.h * y;
        let across = along(&h.render(), pt(r.x - 2.0, y), pt(r.x + 12.0, y));
        let edge = across.iter().map(|c| c.contrast(Color::WHITE)).fold(1.0, f32::max);
        assert!(edge > 3.0, "{edge} at number {i}");
    }
}

#[test]
fn every_page_dot_can_be_seen() {
    let mut h = harness(|s, _| on_white(page_dots(5, bind!(s.pick)).label("Page")));
    let r = h.get("Page").rect;
    let p = h.render();
    let row = along(&p, pt(r.x, r.center().y), pt(r.right(), r.center().y));
    let seen: Vec<bool> = row.iter().map(|c| c.contrast(Color::WHITE) > 3.0).collect();
    assert_eq!(seen.windows(2).filter(|w| w[1] && !w[0]).count(), 5);
}

#[test]
fn a_tooltip_casts_a_small_shadow() {
    let mut h = harness(|_, _| on_white(button("Help").tooltip("More about this")));
    let at = h.get("Help").rect.center();
    h.move_to(at);
    h.run(2.0);
    let r = h.drawn().into_iter().rfind(|d| d.kind == "glass").unwrap().rect;
    let p = h.render();
    let shade = |below: f32| color(&p, pt(r.center().x, r.bottom() + below)).contrast(Color::WHITE);
    assert!(shade(2.0) > 1.02 && shade(24.0) < 1.02, "{} {}", shade(2.0), shade(24.0));
}

#[test]
fn quiet_badges_follow_the_wanted_contrast() {
    for (more, least) in [(false, 4.5), (true, 7.0)] {
        let mut h = harness(|_, cx| on_white(badge("New").color(cx.theme.colors.orange).subtle()));
        h.settings(Settings { increase_contrast: more, reduce_motion: true, ..Default::default() });
        let drawn = h.drawn();
        let i = drawn.iter().position(|d| d.kind == "text").unwrap();
        let (fill, ink) = (drawn[i - 1].color, drawn[i].color);
        let contrast = ink.contrast(fill.over(Color::WHITE));
        assert!(contrast >= least, "{contrast} instead of {least}");
    }
}

#[test]
fn controls_and_buttons_share_one_shade_of_the_accent() {
    for dark in [false, true] {
        let k = if dark { Theme::dark() } else { Theme::light() }.colors;
        for accent in
            [None, Some(k.pink), Some(k.purple), Some(k.green), Some(Color::BLACK), Some(Color::hex(0x102060))]
        {
            let mut h = harness(|_, _| {
                let all = column((
                    toggle("Switch", true).hide_label(),
                    slider(0.0..=1.0, 1.0).label("Slider").width(100.0),
                    checkbox("Box", true),
                    row((button("Glass").prominent(), button("Flat").prominent())).glass(8.0),
                    progress_bar(1.0).label("Bar").width(100.0),
                ));
                all.gap(12.0).el()
            });
            if dark {
                h = h.dark();
            }
            h.settings(Settings { accent, reduce_motion: true, ..Default::default() });
            let p = h.render();
            let at = |name: &str, x: f32, y: f32| {
                let r = h.get(name).rect;
                color(&p, pt(r.x + x, r.y + r.h * y))
            };
            let all = [at("Switch", 6.0, 0.5), at("Slider", 4.0, 0.5), at("Box", 4.5, 0.4), at("Flat", 7.0, 0.5)];
            for c in all {
                assert!(close(c, all[0]), "{all:?}, dark: {dark}, accent: {accent:?}");
                // It can be seen.
                let behind = if dark { k.background } else { k.surface };
                assert!(c.contrast(behind) > if accent == Some(k.green) { 2.0 } else { 3.0 }, "{c:?}, dark: {dark}");
            }
        }
    }
}

#[test]
fn the_knob_of_a_switch_stands_out_from_its_track_with_every_accent() {
    for accent in [Color::BLACK, Color::WHITE, Color::hex(0xFFCC00)] {
        let mut h = harness(|_, _| column((toggle("Switch", true).hide_label(),)).el()).dark();
        h.settings(Settings { accent: Some(accent), reduce_motion: true, ..Default::default() });
        let p = h.render();
        let r = h.get("Switch").rect;
        let [track, knob] = [8.0, r.w - 14.0].map(|x| color(&p, pt(r.x + x, r.center().y)));
        assert!(track.contrast(knob) > 1.4, "{track:?}, {knob:?}, accent: {accent:?}");
    }
}

#[test]
fn words_can_be_read_while_light_turns_into_dark() {
    let mut h = Harness::with_size((), 800.0, 600.0, |_, _| {
        let words = (0..48).map(|i| text(format!("Word {i}")).height(40.0).center());
        grid_columns(6, 10.0, words).padding(20.0).el()
    });
    h.settle();
    let names: Vec<_> = (0..48).map(|i| format!("Word {i}")).collect();
    h.input(Input::System(SystemSettings { appearance: Appearance::Dark, ..Default::default() }));
    let mut worst = 0;
    for _ in 0..30 {
        h.run(1.0 / 60.0);
        let p = h.render();
        let lost = names.iter().filter(|n| {
            let r = h.get(n).rect;
            let behind = color(&p, r.origin() * (1.0 / K));
            let across = (0..r.w as u32).flat_map(|x| (0..r.h as u32).map(move |y| (x, y)));
            let ink = across.map(|(x, y)| {
                let [a, b, c, _] = p.get(r.x as u32 + x, r.y as u32 + y);
                Color::hex(u32::from_be_bytes([0, a, b, c])).contrast(behind)
            });
            ink.fold(1.0, f32::max) < 2.5
        });
        worst = worst.max(lost.count());
    }
    assert!(worst < names.len() / 3, "{worst} of {} words are lost at once", names.len());
}

#[test]
fn cards_glide_to_their_places_when_the_number_of_columns_changes() {
    fn cards() -> Vec<El<()>> {
        (1..=6).map(|n| text(n.to_string()).height(50.0)).collect()
    }
    let views: [fn(&(), &ViewCx) -> El<()>; 2] =
        [|_, _| grid(100.0, 0.0, cards()), |_, _| masonry(100.0, 0.0, cards())];
    for view in views {
        let mut h = Harness::with_size((), 299.0, 200.0, view);
        h.settle();
        let before = h.get("3").rect.origin();
        assert_eq!(before, pt(0.0, 50.0));
        h.resize(300.0, 200.0);
        h.step(1.0 / 60.0);
        let mut last = h.get("3").rect.x;
        assert!(last < 60.0, "jumped to {last}");
        while h.is_animating() {
            h.step(1.0 / 60.0);
            let x = h.get("3").rect.x;
            assert!((x - last).abs() < 45.0, "from {last} to {x}");
            last = x;
        }
        assert_eq!(h.get("3").rect.origin(), pt(200.0, 0.0));
    }
}

#[test]
fn a_narrow_date_field_still_shows_the_whole_date() {
    let day = Date::new(2028, 12, 28).unwrap();
    let mut h = Harness::with_size((), 120.0, 32.0, move |_, _| date_picker(day).el()).scale(4.0);
    h.settle();
    let image = h.render();
    let is_ink = |x: u32| (0..image.height).any(|y| image.get(x, y)[0].abs_diff(image.get(32, 24)[0]) > 60);
    // The end of the text, which is what comes before the button of 32 points.
    let end = (0..88 * 4).rev().find(|x| is_ink(*x)).unwrap() as f32 / 4.0;
    assert!((60.0..87.0).contains(&end), "{end}");
}

#[test]
fn a_label_that_is_cut_off_keeps_clear_of_the_ends_of_its_button() {
    let mut h = harness(|_, _| on_white(button("Benachrichtigungseinstellungen").bordered().width(120.0)));
    let (p, r) = (h.render(), h.get("Benachrichtigungseinstellungen").rect);
    let line = |x: f32| along(&p, pt(r.x + x, r.y + 8.0), pt(r.x + x, r.bottom() - 8.0));
    let has_ink = |x: f32| line(x).iter().any(|c| c.contrast(line(3.0)[0]) > 2.0);
    assert!((4..9).all(|x| !has_ink(x as f32) && !has_ink(r.w - x as f32)));
    assert!((9..20).any(|x| has_ink(x as f32)));
}

#[test]
fn a_title_can_be_read_whatever_scrolls_beneath_it() {
    for (dark, behind) in [(false, Color::BLACK), (true, Color::WHITE)] {
        let view = move |_: &(), _: &ViewCx| scroll_page("Songs", ().height(900.0).background(behind, 0.0)).el();
        let mut h = Harness::with_size((), 400.0, 300.0, view).scale(K);
        let ink = if dark { Theme::dark() } else { Theme::light() }.colors.label;
        if dark {
            h = h.dark();
        }
        h.wheel(pt(200.0, 150.0), -200.0);
        h.settle();
        let title = h.drawn().into_iter().rfind(|d| d.kind == "text" && d.rect.y < 40.0).unwrap().rect;
        let p = h.screenshot(if dark { "title-dark" } else { "title" });
        for y in [title.y, title.center().y, title.bottom() - 6.0] {
            let there = color(&p, pt(title.x - 8.0, y));
            assert!(there.contrast(ink) > 4.5, "{:.2} at {y}", there.contrast(ink));
        }
    }
}

/// Told by what screen readers hear about the parts, which come from the widths of the text.
#[test]
fn the_parts_of_a_narrow_date_field_end_before_its_button() {
    let day = Date::new(2028, 12, 28).unwrap();
    for w in 118..170 {
        let mut h = Harness::with_size((), w as f32, 32.0, move |_, _| date_picker(day).el());
        h.settle();
        let t = h.access_tree();
        let parts = t.nodes.iter().filter(|n| n.1.role() == accesskit::Role::SpinButton);
        let ends: Vec<_> = parts.filter_map(|n| n.1.bounds()).map(|b| b.x1).collect();
        assert!(ends.len() == 3 && ends.iter().all(|x| *x < f64::from(w - 32)), "{w}: {ends:?}");
    }
}

#[test]
fn pickers_in_a_form_are_as_wide_as_the_widest() {
    let h = harness(|s, _| {
        let short = picker([(0, "On"), (1, "Off")], bind!(s.pick)).label("Short");
        let long = picker([(0, "Never"), (1, "When it is connected to power")], bind!(s.pick)).label("Long");
        let own = picker([(0, "Own")], bind!(s.pick)).label("Own").width(90.0);
        section("", (form_row("Sound", short), form_row("Sleep", long), form_row("Width", own))).el()
    });
    let [short, long, own] = ["Short", "Long", "Own"].map(|n| h.get(n).rect);
    assert_eq!((short.x, short.w), (long.x, long.w));
    assert_eq!((own.w, own.right()), (90.0, long.right()));
}

#[test]
fn a_long_placeholder_ends_with_an_ellipsis() {
    let mut h = harness(|s, _| {
        on_white(text_field(bind!(s.text)).placeholder("Benachrichtigungen").label("Field").width(100.0))
    });
    let p = h.render();
    let r = h.get("Field").rect;
    let ground = color(&p, pt(r.x + 5.0, r.center().y));
    let ink = |x: f32, from: f32, to: f32| along(&p, pt(x, from), pt(x, to)).iter().any(|c| c.contrast(ground) > 1.5);
    let last = (0..180).map(|x| r.right() - x as f32 / K).find(|x| ink(*x, r.y + 6.0, r.bottom() - 6.0)).unwrap();
    // Nothing but dots at the end, which stand below the middle of the letters.
    for i in 0..10 {
        assert!(!ink(last - i as f32 / K, r.y + 6.0, r.center().y + 1.0), "a letter ends {i} pixels before {last}");
    }
}

#[test]
fn the_focus_ring_can_be_seen_on_every_colour() {
    for dark in [false, true] {
        let k = if dark { Theme::dark() } else { Theme::light() }.colors;
        let blue_night = Color::hex(0x0A1E4A);
        for behind in [k.background, k.surface, k.accent, k.pink, k.orange, blue_night, Color::hex(0x7FB2FF)] {
            let mut h = harness(move |_, _| {
                button("Go").position_in(Align::Center, Align::Center).background(behind, 0.0).el()
            });
            if dark {
                h = h.dark();
            }
            h.key(NamedKey::Tab);
            h.run(1.0);
            let r = h.get("Go").rect;
            let p = h.render();
            // Across the ring, from well outside to the button.
            let across = along(&p, pt(r.center().x, r.y - 12.0), pt(r.center().x, r.y - 1.0));
            // The ring stands out from what it lies on, or else from the line along it.
            let best = across.iter().flat_map(|a| across.iter().map(|b| a.contrast(*b))).fold(1.0, f32::max);
            assert!(best > 3.0, "{best} on {behind:?}, dark: {dark}");
        }
    }
}

/// Where the red of a badge is.
fn badge_of_a_tab(h: &mut Harness<S>) -> Rect {
    let p = h.render();
    let red = |c: &[u8; 4]| c[0] > 180 && c[1] < 90 && c[2] < 90;
    let found = p.data.as_chunks::<4>().0.iter().enumerate().filter(|(_, c)| red(c));
    let at = |i: usize| pt((i as u32 % p.width) as f32 / K, (i as u32 / p.width) as f32 / K);
    let pixel = |i| Rect::from_origin_size(at(i), Size::square(1.0 / K));
    found.map(|(i, _)| pixel(i)).reduce(|a, b| a.union(&b)).expect("there is a badge")
}

#[test]
fn the_badge_of_a_tab_stays_whole_and_on_its_tab() {
    for (w, text) in [(390.0, "3"), (390.0, "12"), (390.0, "99+"), (800.0, "3"), (800.0, "128")] {
        let mut h = harness(move |s, _| {
            let tabs = [tab(0, icons::INBOX, "Inbox").badge(text), tab(1, icons::SEND, "Sent")];
            on_white(tab_bar(tabs, bind!(s.pick)))
        });
        h.resize(w, 200.0);
        h.settle();
        let badge = badge_of_a_tab(&mut h);
        let tab = h.get("Inbox").rect;
        // Its round end is within the round end of the tab.
        let end = |r: Rect| (pt(r.right() - r.h / 2.0, r.center().y), r.h / 2.0);
        let ((own, small), (around, large)) = (end(badge), end(tab));
        let away = if own.x < around.x { (own.y - around.y).abs() } else { own.distance(around) };
        assert!(away + small <= large, "{text} at {w}: {badge:?} on {tab:?}");
        // The ring around the tab goes past it.
        h.key(NamedKey::Tab);
        h.settle();
        assert_eq!(h.focused().unwrap().label, "Inbox");
        assert_eq!(badge_of_a_tab(&mut h), badge, "{text} at {w}");
    }
}

#[test]
fn the_label_of_the_selected_tab_can_be_read() {
    for dark in [false, true] {
        for more in [false, true] {
            for w in [390.0, 800.0] {
                let mut h = harness(move |s, cx| {
                    let tabs = [tab(0, icons::INBOX, "HHHHHH"), tab(1, icons::SEND, "Sent")];
                    layers((
                        ().el().fill().background(cx.theme.colors.surface, 0.0),
                        tab_bar(tabs, bind!(s.pick)).center(),
                    ))
                });
                h.settings(Settings { reduce_motion: true, increase_contrast: more, ..Default::default() });
                h = if dark { h.dark() } else { h };
                h.resize(w, 200.0);
                h.settle();
                let (p, r) = (h.render(), h.get("HHHHHH").rect);
                // Along the label on a phone, through icon and label in a wide window.
                let y = if w < 640.0 { r.bottom() - 11.5 } else { r.center().y - 2.0 };
                let row = along(&p, pt(r.x + 14.0, y), pt(r.right() - 14.0, y));
                let seen = row.iter().map(|c| c.contrast(row[0])).fold(1.0, f32::max);
                let least = if more { 7.0 } else { 4.5 };
                assert!(seen >= least, "{seen} at {w}, dark {dark}, more contrast {more}");
            }
        }
    }
}

#[test]
fn the_selected_part_of_a_time_leaves_the_colon_visible() {
    let mut h = harness(|_, _| on_white(time_picker(Binding::new(Time::hm(9, 41), |_, _, _| {})).label("Time")));
    h.key(NamedKey::Tab);
    let r = h.get("Time").rect;
    let p = h.render();
    let row = |y: f32| along(&p, pt(r.x + 10.0, r.center().y + y), pt(r.right() - 34.0, r.center().y + y));
    let accent = Theme::light().colors.accent;
    let end = row(0.0).iter().rposition(|c| close(*c, accent)).expect("a part is selected");
    // The dots of the colon are right behind it.
    let dots = (-6..=6).any(|y| row(y as f32)[end + 1..end + 10].iter().any(|c| c.contrast(Color::WHITE) > 3.5));
    assert!(dots);
}

#[test]
fn the_percentage_in_a_ring_keeps_clear_of_it() {
    let mut h = harness(|_, _| on_white(progress_ring(1.0).size(80.0).show_percent().label("Ring")));
    let p = h.render();
    let r = h.get("Ring").rect;
    let inner = 80.0 / 2.0 - 80.0 / 8.0;
    let c = r.center();
    for side in [-1.0, 1.0] {
        let gap = along(&p, c + pt(side * (inner - 5.0), 0.0), c + pt(side * (inner - 2.0), 0.0));
        assert!(gap.iter().all(|c| close(*c, Color::WHITE)), "{gap:?}");
    }
}

#[test]
fn a_link_in_quiet_text_keeps_its_colour() {
    let mut h = harness(|_, _| {
        let read = |t: Text| t.title().secondary().link(0..5, |_: &mut S, _| {});
        let texts = [read(text("HHHHH and more")).el(), read(text("HHHHH and more")).disabled(true)];
        on_white(column(texts).gap(20.0))
    });
    let p = h.render();
    let links: Vec<_> = h.nodes().into_iter().filter(|n| n.role == accesskit::Role::Link).map(|n| n.rect).collect();
    // The darkest colour across the stems of the letters.
    let darkest = |r: &Rect| {
        let row = along(&p, pt(r.x, r.y + r.h * 0.4), pt(r.right(), r.y + r.h * 0.4));
        row.iter().map(|c| c.contrast(Color::WHITE)).fold(1.0, f32::max)
    };
    let [link, disabled] = [&links[0], &links[1]].map(darkest);
    assert!(link >= 4.5, "{link}");
    assert!((1.5..3.0).contains(&disabled), "{disabled}");
}

#[test]
fn a_disabled_chip_that_is_on_can_still_be_read() {
    let mut h = harness(|_, _| on_white(chip("HHHHHH").selected(true).disabled(true)));
    let r = h.get("HHHHHH").rect;
    let p = h.render();
    let row = along(&p, pt(r.x + 6.0, r.center().y - 2.0), pt(r.right() - 6.0, r.center().y - 2.0));
    let seen = row.iter().map(|c| c.contrast(row[0])).fold(1.0, f32::max);
    assert!(seen > 2.0, "{seen}");
}

#[test]
fn the_first_and_the_last_star_stand_at_the_edges() {
    let mut h = harness(|_, _| on_white(rating(5.0).label("Stars")));
    let r = h.get("Stars").rect;
    let p = h.render();
    let row = along(&p, pt(r.x - 4.0, r.y + r.h * 0.42), pt(r.right() + 4.0, r.y + r.h * 0.42));
    let ink = |c: &Color| c.contrast(Color::WHITE) > 1.5;
    let (from, to) = (row.iter().position(ink).unwrap() as f32 / K, row.iter().rposition(ink).unwrap() as f32 / K);
    let after = r.w + 8.0 - to;
    assert!((from - after).abs() < 1.1 && from < 7.0, "{from} before and {after} after the stars");
}

/// The strongest contrast within `r` with the colour that is most frequent there.
fn contrast_in(p: &Pixels, r: Rect) -> f32 {
    let rows = (r.y * K) as usize..(r.bottom() * K) as usize;
    let all: Vec<[u8; 4]> = rows
        .flat_map(|y| ((r.x * K) as usize..(r.right() * K) as usize).map(move |x| y * p.width as usize + x))
        .map(|i| p.data.as_chunks::<4>().0[i])
        .collect();
    let often = |c: &[u8; 4]| all.iter().filter(|o| *o == c).count();
    let color = |c: &[u8; 4]| Color::rgb(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let behind = color(all.iter().step_by(7).max_by_key(|c| often(c)).unwrap());
    all.iter().map(|c| color(c).contrast(behind)).fold(1.0, f32::max)
}

#[test]
fn components_can_be_read_and_seen_on_the_accent_colour() {
    let (blue, yellow, black) = (Color::hex(0x0A66F0), Color::hex(0xFFCC00), Color::hex(0x111111));
    for (dark, accent) in [false, true].into_iter().flat_map(|d| [blue, yellow, black].map(|a| (d, a))) {
        let mut h = harness(|s, cx| {
            let tint = cx.theme.colors.accent;
            let segments = segmented([(0, "HHH"), (1, "Two")], bind!(s.pick)).label("Segments");
            let tabs = tab_bar([tab(0, icons::INBOX, "HHHH"), tab(1, icons::SEND, "MMMM")], bind!(s.pick));
            let words = row((button("Glass"), segments, card(text("Card")).access_label("Card"), tabs));
            let marks = row((
                toggle("Switch", true).hide_label(),
                checkbox("Box", true).hide_label(),
                chip("Chip").selected(true),
                slider(0.0..=1.0, 0.5).label("Slider").width(100.0),
            ));
            let all = column((words.gap(16.0), marks.gap(16.0))).gap(16.0).padding(20.0);
            all.foreground(cx.theme.fill_color(tint).1).fill().background(tint, 0.0)
        });
        h = if dark { h.dark() } else { h };
        h.settings(Settings { reduce_motion: true, accent: Some(accent), ..Default::default() });
        h.settle();
        let p = h.render();
        for name in ["Glass", "Segments", "Card", "HHHH", "MMMM", "Chip"] {
            let r = h.get(name).rect;
            // The selected segment is the first half.
            let r = if name == "Segments" { rect(r.x + 6.0, r.y + 6.0, r.w / 2.0 - 12.0, r.h - 12.0) } else { r };
            let seen = contrast_in(&p, r.expand(-r.h.min(20.0) * 0.2));
            // Dark glass gets some of the light of a bright colour behind it.
            let glass = !["Segments", "Card", "Chip"].contains(&name);
            let least = if dark && glass { 4.2 } else { 4.5 };
            assert!(seen >= least, "{name}: {seen} on {accent:?}, dark {dark}");
        }
        // Where only the tint would be.
        for name in ["Switch", "Box", "Slider"] {
            let r = h.get(name).rect;
            let seen = contrast_in(&p, rect(r.x - 1.0, r.y, r.w * 0.3, r.h));
            assert!(seen >= 3.0, "{name}: {seen} on {accent:?}, dark {dark}");
        }
    }
}

#[test]
fn what_is_typed_on_the_accent_colour_can_be_read() {
    for dark in [false, true] {
        let mut h = harness(|s, cx| {
            let tint = cx.theme.colors.accent;
            let field = text_field(bind!(s.text)).label("Field").width(200.0).padding(20.0);
            field.foreground(cx.theme.fill_color(tint).1).fill().background(tint, 0.0)
        });
        h = if dark { h.dark() } else { h };
        h.key(NamedKey::Tab);
        h.type_text("HHHHHH");
        h.settle();
        let r = h.get("Field").rect;
        let seen = contrast_in(&h.render(), rect(r.x + 11.0, r.y + 7.0, 40.0, r.h - 14.0));
        assert!(seen >= 4.0, "{seen}, dark {dark}");
    }
}

#[test]
fn an_error_on_the_accent_colour_can_be_read() {
    for (dark, tint) in [false, true].into_iter().flat_map(|d| [0x0A6CF0, 0xC81E3A, 0x2FB34A].map(|c| (d, c))) {
        let mut h = harness(move |s, cx| {
            let (tint, ink) = cx.theme.fill_color(Color::hex(tint));
            let field = text_field(bind!(s.text)).label("Field").error(Some("Wrong")).width(200.0).padding(20.0);
            field.foreground(ink).tint(tint).fill().background(tint, 0.0)
        });
        h = if dark { h.dark() } else { h };
        h.settle();
        let drawn = h.drawn();
        let behind = drawn.iter().find(|d| d.kind == "fill").unwrap().color;
        let words = drawn.iter().filter(|d| d.kind == "text").map(|d| d.color.contrast(behind));
        let error = words.reduce(f32::min).expect("the message");
        assert!(error >= 4.4, "{error} on {behind:?}, dark {dark}");
    }
}

#[test]
fn the_focus_ring_stays_on_the_glass_of_a_toolbar_group() {
    let mut h = harness(|_, _| {
        let group = toolbar_group((toolbar_button(icons::PLUS, "Add"), toolbar_button(icons::TRASH, "Delete")));
        on_white(toolbar("Rows").trailing(group))
    });
    for _ in 0..2 {
        h.key(NamedKey::Tab);
        h.settle();
        let drawn = h.drawn();
        let glass = drawn.iter().find(|d| d.kind == "glass").unwrap().rect;
        let ring = drawn.iter().rfind(|d| d.kind == "stroke" && d.alpha > 0.1).unwrap().rect;
        assert!(glass.contains_rect(&ring), "{ring:?} passes {glass:?}");
    }
}

#[test]
fn the_chevron_of_a_disclosure_stands_where_the_content_begins() {
    let mut h = harness(|_, _| {
        let content = ().size(60.0, 40.0).background(Color::BLACK, 0.0);
        on_white(disclosure("", true, content).tint(Color::BLACK).width(200.0))
    });
    h.settle();
    let content = h.drawn().into_iter().rfind(|d| d.kind == "fill" && d.rect.h == 40.0).unwrap().rect;
    let p = h.render();
    let dark = |x: u32, y: u32| p.get(x, y)[0] < 128;
    let rows = ((content.y - 30.0) * K) as u32..((content.y - 2.0) * K) as u32;
    let first = (0..p.width).find(|x| rows.clone().any(|y| dark(*x, y))).expect("a chevron") as f32 / K;
    assert!((first - content.x).abs() <= 0.75, "{first} instead of {}", content.x);
}
