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
