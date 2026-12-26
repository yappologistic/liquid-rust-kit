//! Something colourful to look at through the glass, drawn without image files.

use liquid_rust::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wallpaper {
    #[default]
    Dunes,
    Aurora,
    Print,
}

impl Wallpaper {
    /// What suits text and buttons that are directly on it.
    pub fn appearance(self) -> Appearance {
        if self == Wallpaper::Print { Appearance::Light } else { Appearance::Dark }
    }
}

pub struct Backdrop(pub Wallpaper);
impl_view!(Backdrop);

impl<S: 'static> Widget<S> for Backdrop {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        cx.scene.push_clip(r, 0.0);
        match self.0 {
            Wallpaper::Dunes => dunes(cx.scene, r),
            Wallpaper::Aurora => aurora(cx.scene, r),
            Wallpaper::Print => print(cx, r),
        }
        cx.scene.pop_clip();
    }
}

fn dunes(scene: &mut Scene, r: Rect) {
    let sky = Gradient::vertical(&[0x2B2D6E, 0x8A4C8C, 0xF0846C, 0xFFD08A].map(Color::hex));
    scene.fill(r, 0.0, sky);
    let sun = Rect::from_center_size(pt(r.x + r.w * 0.64, r.y + r.h * 0.42), Size::square(r.h * 0.26));
    scene.shadow(sun, Corners::CAPSULE, 60.0, Point::ZERO, Color::hex(0xFFE2A8).alpha(0.7), false);
    scene.fill(sun, Corners::CAPSULE, Gradient::vertical(&[0xFFF3CF, 0xFFC978].map(Color::hex)));
    let hills = [
        (0.10, 0.66, 1.1, 0x9C4A6E, 0x6A2F63),
        (0.85, 0.70, 1.2, 0x7A3566, 0x4B2358),
        (0.38, 0.82, 1.3, 0x4E2560, 0x2C1748),
        (1.00, 0.90, 1.0, 0x2A1746, 0x170D30),
    ];
    for (x, y, w, top, bottom) in hills {
        let size = size(r.w * w, r.w * w * 0.62);
        let hill = rect(r.x + r.w * x - size.w / 2.0, r.y + r.h * y, size.w, size.h);
        scene.fill(hill, Corners::CAPSULE, Gradient::vertical(&[top, bottom].map(Color::hex)));
    }
}

fn aurora(scene: &mut Scene, r: Rect) {
    let colors = [0x0B1026, 0x1D8A8A, 0x5B3FD6, 0xE0569B, 0x12204F].map(Color::hex);
    scene.mesh_gradient(r, 0.0, &colors, 3.4);
}

/// Straight lines and letters show best how glass bends light.
fn print<S: 'static>(cx: &mut PaintCx<S>, r: Rect) {
    cx.scene.fill(r, 0.0, Color::hex(0xF4EFE6));
    let step = 28.0;
    for i in 0..(r.w / step) as usize + 1 {
        cx.scene.fill(rect(r.x + i as f32 * step, r.y, 1.0, r.h), 0.0, Color::hex(0x1B2A41).alpha(0.16));
    }
    for i in 0..(r.h / step) as usize + 1 {
        cx.scene.fill(rect(r.x, r.y + i as f32 * step, r.w, 1.0), 0.0, Color::hex(0x1B2A41).alpha(0.16));
    }
    let style = TextStyle::new((r.w / 7.0).clamp(48.0, 170.0), 800.0);
    let lines = [("Light", 0xE4572E), ("bends", 0x1B2A41), ("here", 0x17A398)];
    let mut y = r.y + r.h * 0.12;
    for (word, color) in lines {
        let layout = cx.text(word, &style, TextOptions::default());
        let x = r.x + (r.w - layout.size().w) / 2.0;
        cx.scene.text(&layout, pt(x, y), Color::hex(color));
        y += layout.size().h * 0.92;
    }
}
