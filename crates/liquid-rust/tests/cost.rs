//! Limits to what frames cost the graphics card. The numbers are not sacred, but should only
//! ever go up on purpose. `cargo run --release -p gallery --example frames` shows more.

use liquid_rust::*;

#[derive(Default)]
struct App {
    text: String,
    on: bool,
}

fn view(app: &App, cx: &ViewCx) -> El<App> {
    let bar = toolbar("Rows")
        .trailing(toolbar_group((toolbar_button(icons::PLUS, "Add"), toolbar_button(icons::TRASH, "Delete"))));
    let line = |_: &App, i| list_row(format!("Row {i}"));
    let page = list_page(bar, lazy_list(1000, line)).background(cx.theme.colors.background, 0.0);
    let glass = (0..6).map(|i| button(format!("Glass {i}")).style(ButtonStyle::Glass)).collect::<Vec<_>>();
    let sheet = column((
        text_field(bind!(app.text)).label("Name"),
        toggle("Switch", bind!(app.on)),
        grid(100.0, 12.0, glass)
            .padding(20.0)
            .background(Gradient::diagonal(&[cx.theme.colors.blue, cx.theme.colors.pink]), 22.0),
    ))
    .gap(16.0)
    .padding(40.0);
    row((page.flex(1.0), sheet.width(420.0))).items(Align::Stretch).el()
}
fn harness() -> Harness<App> {
    let mut h = Harness::with_size(App::default(), 1000.0, 700.0, view);
    h.settle();
    h
}
/// What part of the window shaders ran for.
fn share(s: FrameStats) -> f64 {
    s.shaded as f64 / (1000.0 * 700.0)
}

#[test]
fn glass_shares_its_blurred_backdrop() {
    let s = harness().draw();
    assert!(s.glasses >= 7, "{s:?}");
    // One for the soft edge below the toolbar, and one for all the glass.
    assert!(s.captures <= 2 && s.passes <= 9, "{s:?}");
    assert!(share(s) < 2.5, "{s:?}");
}

#[test]
fn nothing_new_costs_nothing() {
    let mut h = harness();
    h.draw();
    h.frame();
    assert_eq!(h.draw_changes(), FrameStats::default());
}

/// The end of most animations is too small to see, but still asks for frames.
#[test]
fn nothing_new_costs_nothing_with_glass_in_the_corner() {
    let view = |at: &u32, _: &ViewCx| {
        let lines = (0..40).map(|i| list_row(format!("Line {i}"))).collect::<Vec<_>>();
        tab_view(
            [tab(0, icons::HOUSE, "First"), tab(1, icons::STAR, "Second")],
            *at,
            scroll_page("Page", column(lines)),
        )
    };
    let mut h = Harness::with_size(0, 1000.0, 700.0, view);
    h.wheel(pt(500.0, 400.0), -200.0);
    h.settle();
    h.draw();
    h.frame();
    assert_eq!(h.draw_changes(), FrameStats::default());
}

#[test]
fn small_changes_only_redraw_their_surroundings() {
    let mut h = harness();
    h.click_label("Name");
    h.draw();
    h.run(0.54);
    let caret = h.draw_changes();
    assert!(caret.shaded > 0 && share(caret) < 0.01, "{caret:?}");
    h.type_text("a");
    let typing = h.draw_changes();
    assert!(typing.shaded > 0 && share(typing) < 0.05 && typing.captures == 0, "{typing:?}");
}

#[test]
fn content_on_glass_changes_without_blurring_again() {
    let mut h = harness();
    h.draw();
    let r = h.get("Glass 3").rect;
    h.move_to(r.center());
    h.run(0.05);
    let s = h.draw_changes();
    assert!(s.glasses > 0 && s.captures == 0 && share(s) < 0.3, "{s:?}");
    h.wheel(pt(200.0, 400.0), -40.0);
    assert!(h.draw_changes().captures > 0, "what is behind the toolbar has moved");
}

#[test]
fn glass_over_a_single_colour_needs_no_blur() {
    let glass = |_: &(), _: &ViewCx| button("Plain").style(ButtonStyle::Glass).padding(100.0).el();
    let mut h = Harness::with_size((), 400.0, 300.0, glass);
    h.settle();
    let s = h.draw();
    assert!(s.glasses == 1 && s.passes == 1 && s.samples < 5000, "{s:?}");
}

#[test]
fn glass_that_changes_sides_costs_no_more_than_glass_that_does_not() {
    struct Sky(f32);
    impl_view!(Sky);
    impl<S: 'static> Widget<S> for Sky {
        type State = ();
        fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
            let sky = Gradient::vertical(&[Color::WHITE, Color::gray(0.9), Color::BLACK, Color::gray(0.1)]);
            cx.scene.fill(rect(0.0, -self.0, 400.0, 1600.0), 0.0, sky);
        }
    }
    let view = |shift: &f32, _: &ViewCx| {
        let bar = row((button("Edit"), button("Share"))).gap(10.0).padding(20.0);
        layers((Sky(*shift).fill(), bar.position_in(Align::Center, Align::End))).fill()
    };
    let scroll = |settings: Settings| {
        let mut h = Harness::with_size(0.0, 400.0, 300.0, view);
        h.settings(settings);
        h.settle();
        h.draw();
        let mut all = Vec::new();
        for i in 1..=60 {
            h.update(|shift| *shift = i as f32 * 20.0);
            h.step(1.0 / 60.0);
            all.push(h.draw_changes());
        }
        h.settle();
        h.draw_changes();
        h.frame();
        assert_eq!(h.draw_changes(), FrameStats::default(), "it comes to rest");
        all
    };
    // Dark glass stays dark if it is told to hide what is behind it.
    let dark = Settings { appearance: Some(Appearance::Dark), ..Default::default() };
    let turning = scroll(dark.clone());
    let fixed = scroll(Settings { increase_contrast: true, ..dark });
    for (a, b) in turning.iter().zip(&fixed) {
        assert!(a.captures <= b.captures && a.passes <= b.passes, "{a:?} instead of {b:?}");
        assert!(a.shaded as f64 <= b.shaded as f64 * 1.02, "{a:?} instead of {b:?}");
        assert!(a.uploaded as f64 <= b.uploaded as f64 * 1.1, "{a:?} instead of {b:?}");
    }
}

#[test]
fn a_menu_costs_no_more_while_it_grows() {
    let view = |_: &(), _: &ViewCx| {
        let m = menu([menu_item::<()>("New"), menu_item("Share"), menu_item("Close")]);
        let back = Gradient::diagonal(&[Color::WHITE, Color::BLACK]);
        menu_button("File", m).padding(100.0).background(back, 0.0).el()
    };
    let mut h = Harness::with_size((), 400.0, 400.0, view);
    h.click_label("File");
    h.settle();
    let open = h.draw();
    h.key(NamedKey::Escape);
    while h.is_animating() {
        h.step(1.0 / 60.0);
        let s = h.draw();
        assert!(s.captures <= open.captures && s.passes <= open.passes, "{s:?} after {open:?}");
        assert!(s.shaded as f64 <= open.shaded as f64 * 1.05, "{s:?} after {open:?}");
    }
}

#[test]
fn toolbars_cost_no_more_glass_while_pages_move() {
    struct Path(Vec<u32>);
    let view = |s: &Path, _: &ViewCx| {
        let page = |name: &str, n: usize| {
            let buttons = (0..n).map(|i| toolbar_button(icons::PLUS, format!("Add {i}"))).collect::<Vec<_>>();
            let bar = toolbar(name).trailing(toolbar_group(buttons)).trailing(icon_button(icons::SEARCH, "Find"));
            scroll_page(bar, column((0..40).map(|i| text(format!("line {i}"))).collect::<Vec<_>>()))
        };
        navigation_stack(bind!(s.0), page("Home", 2), move |_| page("Page", 3)).el()
    };
    let mut h = Harness::with_size(Path(Vec::new()), 600.0, 500.0, view);
    h.update(|s| s.0.push(1));
    h.settle();
    let rest = h.draw();
    h.update(|s| s.0.clear());
    while h.is_animating() {
        h.step(1.0 / 60.0);
        let s = h.draw();
        assert!(s.captures <= rest.captures, "{s:?} after {rest:?}");
    }
}

#[test]
fn a_hairline_around_the_window_does_not_touch_the_middle() {
    let mut s = Scene::new();
    let r = rect(0.0, 0.0, 1000.0, 700.0);
    s.stroke(r, 12.0, 1.0, Color::BLACK);
    s.shadow(r.expand(-100.0), 20.0, 5.0, Point::ZERO, Color::BLACK, true);
    let mut renderer = Renderer::new(&Gpu::headless().unwrap());
    let stats = renderer.render_offscreen(&s, 1000, 700, 1.0, Color::WHITE).unwrap();
    assert!(share(stats) < 0.15, "{stats:?}");
}

/// A plain column that is much longer than the window.
fn long(rows: usize) -> Harness<()> {
    let view = move |_: &(), _: &ViewCx| {
        let row = |i| row((text(format!("Row {i}")), spacer(), icon(icons::STAR))).padding(8.0).el();
        scroll(column((0..rows).map(row).collect::<Vec<_>>())).el()
    };
    let mut h = Harness::with_size((), 400.0, 400.0, view);
    h.settle();
    h.work();
    h
}

#[test]
fn scrolling_costs_the_same_however_much_is_out_of_sight() {
    let painted = |rows| {
        let mut h = long(rows);
        h.wheel(pt(200.0, 200.0), -500.0);
        h.settle();
        let frames = 20;
        h.work();
        for _ in 0..frames {
            h.wheel(pt(200.0, 200.0), -8.0);
        }
        let work = h.work();
        assert_eq!((work.built, work.laid_out, work.shaped), (0, 0, 0), "{work:?}");
        work.painted / frames
    };
    let (some, many) = (painted(100), painted(1000));
    // Rows that are out of sight are looked at, but not what is in them.
    assert!(many < some + 1000 && many < 1300, "{some} and {many}");
}

#[test]
fn another_width_shapes_no_text_again() {
    let long = "Words that go on for more than a single line of the window. ".repeat(20);
    let mut h = Harness::with_size((), 600.0, 400.0, move |_: &(), _: &ViewCx| scroll(text(long.clone())).el());
    h.settle();
    h.work();
    for w in 0..10 {
        h.resize(590.0 - w as f32 * 10.0, 400.0);
    }
    let work = h.work();
    assert!(work.laid_out > 0 && work.shaped == 0, "{work:?}");
}

#[test]
fn a_photo_only_sends_the_size_in_which_it_is_shown() {
    let (w, h) = (2000u32, 1500u32);
    let photo = Image::from_rgba(w, h, vec![200; (w * h * 4) as usize]).unwrap();
    let view = move |_: &(), _: &ViewCx| image(photo.clone()).width(200.0).height(150.0).el();
    let mut h = Harness::with_size((), 400.0, 300.0, view);
    h.settle();
    h.render();
    let sent = h.stats().uploaded;
    assert!(sent > 0 && sent < 1_100_000, "{sent} of 12,000,000 bytes");
}

#[test]
fn a_memo_costs_nothing_until_its_data_changes() {
    #[derive(Default)]
    struct App {
        name: String,
        items: Vec<u32>,
    }
    let view = |app: &App, _: &ViewCx| {
        let items =
            memo(&app.items, |app: &App| column(app.items.iter().map(|i| text(i.to_string())).collect::<Vec<_>>()));
        column((text_field(bind!(app.name)).label("Name"), scroll(items))).el()
    };
    let mut h = Harness::with_size(App { items: (0..500).collect(), ..App::default() }, 400.0, 400.0, view);
    h.click_label("Name");
    h.settle();
    h.work();
    h.type_text("a");
    let typing = h.work();
    assert!(typing.built < 20 && typing.laid_out < 30, "{typing:?}");
    h.update(|a| a.items.push(7));
    assert!(h.work().built > 500);
}
