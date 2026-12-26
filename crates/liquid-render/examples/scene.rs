//! Renders a sample of everything the renderer can draw to `out/`.
//!
//! `cargo run -p liquid-render --example scene`

use liquid_render::*;
fn main() {
    let gpu = Gpu::headless().unwrap();
    println!("{:?}", gpu.adapter.get_info().name);
    let mut r = Renderer::new(&gpu);
    let mut t = TextSystem::new();
    let mut s = Scene::new();
    let win = rect(0., 0., 900., 600.);
    s.mesh_gradient(
        win,
        0.0,
        &[Color::hex(0x1B3A8F), Color::hex(0xE8508A), Color::hex(0xFFB347), Color::hex(0x35C6E8), Color::hex(0x6A3DE8)],
        3.0,
    );
    let big = t.layout(
        "Liquid Glass bends the light that passes through it.",
        &TextStyle::new(44.0, 700.0).line_height(1.1),
        TextOptions::width(420.0),
    );
    s.text(&big, pt(40., 40.), Color::WHITE);
    for i in 0..14 {
        s.line(pt(480. + i as f32 * 30., 20.), pt(420. + i as f32 * 30., 580.), 3.0, Color::white(0.7));
    }
    let body = TextStyle::new(15.0, 500.0);
    for (i, st) in
        [GlassStyle::LIGHT, GlassStyle::DARK, GlassStyle::CLEAR, GlassStyle::LIGHT.tinted(Color::hex(0x0A84FF), 0.75)]
            .into_iter()
            .enumerate()
    {
        let rr = rect(60. + i as f32 * 205., 250., 180., 56.);
        s.glass(Glass::new(rr, Corners::CAPSULE, st));
        let l = t.layout(["Light", "Dark", "Clear", "Tinted"][i], &body, TextOptions::default());
        s.text(
            &l,
            pt(rr.center().x - l.size().w / 2., rr.center().y - l.size().h / 2.),
            if i == 0 { Color::BLACK } else { Color::WHITE },
        );
    }
    s.glass(Glass::new(rect(60., 340., 330., 210.), 34.0, GlassStyle::LIGHT));
    let p = t.layout("Panel title 🎉 العربية 日本語", &TextStyle::new(17.0, 600.0), TextOptions::default());
    s.text(&p, pt(84., 362.), Color::BLACK);
    let p = t.layout(
        "Body copy in the bundled variable font, wrapped to the width of the panel with quarter pixel positioning.",
        &TextStyle::new(13.0, 400.0),
        TextOptions::width(280.0),
    );
    s.text(&p, pt(84., 392.), Color::black(0.7));
    let heart = Icon {
        name: "heart",
        path: "M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5",
        view_box: 24,
    };
    s.icon(heart, rect(84., 480., 24., 24.), 2.0, Color::BLACK);
    s.icon_filled(heart, rect(124., 480., 24., 24.), 2.0, Color::hex(0xFF375F));
    s.arc(pt(190., 492.), 14., 5., 0., 6.3, Color::black(0.1));
    s.arc(pt(190., 492.), 14., 5., -1.57, 4.2, Color::hex(0x34C759));
    s.glass(Glass::merged(
        vec![
            GlassShape { rect: rect(440., 380., 80., 80.), radii: Corners::CAPSULE },
            GlassShape { rect: rect(526., 390., 120., 60.), radii: Corners::CAPSULE },
        ],
        40.,
        GlassStyle::CLEAR,
    ));
    s.shadow(rect(690., 360., 150., 150.), 30.0, 14., pt(0., 8.), Color::black(0.4), false);
    s.fill(rect(690., 360., 150., 150.), 34.0, Gradient::vertical(&[Color::hex(0x64D2FF), Color::hex(0x0A84FF)]));
    s.edge_blur(rect(0., 0., 900., 90.), Edge::Top, 12., Color::black(0.3));
    for (k, n) in [(1.0, "1x"), (2.0, "2x")] {
        let px = r.render_to_image(&s, (900. * k) as u32, (600. * k) as u32, k, Color::BLACK).unwrap();
        println!("{:?}", r.stats());
        px.save_png(format!("out/scene-{n}.png")).unwrap();
    }
    let t0 = std::time::Instant::now();
    for _ in 0..10 {
        r.render_to_image(&s, 1800, 1200, 2.0, Color::BLACK).unwrap();
    }
    println!("10 frames {:?}", t0.elapsed());
}
