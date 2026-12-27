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

pub fn backdrop<S: 'static>(w: Wallpaper) -> El<S> {
    if w == Wallpaper::Dunes { DUNES.el() } else { Abstract(w).el() }
}

struct Abstract(Wallpaper);
impl_view!(Abstract);

impl<S: 'static> Widget<S> for Abstract {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        cx.scene.push_clip(r, 0.0);
        if self.0 == Wallpaper::Print {
            print(cx.scene, r)
        } else {
            aurora(cx.scene, r)
        }
        cx.scene.pop_clip();
    }
}

/// A picture of hills under the sky, for wallpapers and photos.
#[derive(Clone, Copy)]
pub struct Landscape {
    /// From the top to the horizon.
    pub sky: [u32; 4],
    /// The hills far away and close by.
    pub land: [u32; 2],
    /// Where the sun is, in shares of the width and height.
    pub sun: (f32, f32),
    pub stars: bool,
}
impl_view!(Landscape);

pub const DUNES: Landscape = Landscape {
    sky: [0x232A6B, 0x7A4190, 0xE2707A, 0xFFC58A],
    land: [0xA8506F, 0x1C0F35],
    sun: (0.86, 0.58),
    stars: true,
};

impl<S: 'static> Widget<S> for Landscape {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.biggest_or(size(320.0, c.biggest_or(size(320.0, 240.0)).w * 0.75))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let (scene, across) = (&mut *cx.scene, r.w.min(r.h));
        scene.push_clip(r, 0.0);
        scene.fill(r, 0.0, Gradient::vertical(&self.sky.map(Color::hex)));
        for i in 0..if self.stars { 70 } else { 0 } {
            // Steps of the golden ratio spread points evenly, but not in lines.
            let (x, y) = ((i as f32 * 0.618).fract(), (i as f32 / 70.0).powi(2) * 0.42);
            let across = (across / 700.0).min(1.0) * (1.0 + (i % 3) as f32 * 0.6);
            let star = Rect::from_center_size(pt(r.x + r.w * x, r.y + r.h * y), Size::square(across));
            scene.fill(star, Corners::CAPSULE, Color::white(0.75 - y * 1.6));
        }
        let sun = pt(r.x + r.w * self.sun.0, r.y + r.h * self.sun.1);
        let sun = Rect::from_center_size(sun, Size::square(across * 0.28));
        scene.shadow(sun, Corners::CAPSULE, across * 0.08, Point::ZERO, Color::hex(0xFFE2A8).alpha(0.7), false);
        scene.fill(sun, Corners::CAPSULE, Gradient::vertical(&[0xFFF3CF, 0xFFC07A].map(Color::hex)));
        let [far, near] = self.land.map(Color::hex);
        for (i, (x, y, w)) in
            [(0.10, 0.66, 1.1), (0.85, 0.70, 1.2), (0.38, 0.82, 1.3), (1.0, 0.90, 1.0)].iter().enumerate()
        {
            let size = size(r.w * w, r.w * w * 0.62);
            let hill = rect(r.x + r.w * x - size.w / 2.0, r.y + r.h * y, size.w, size.h);
            let color = far.mix(near, i as f32 / 3.0);
            scene.fill(hill, Corners::CAPSULE, Gradient::vertical(&[color, color.mix(near, 0.7)]));
            // Ripples in the sand, which show how glass bends light.
            for i in 0..16 {
                let i = i as f32;
                let ripple = hill.translate(pt(0.0, (9.0 + i * i * 0.9 + i * 5.0) * r.w / 1100.0));
                let light = Color::hex(self.sky[3]).alpha(0.2 - i * 0.01);
                scene.stroke(ripple, Corners::CAPSULE, (r.w / 900.0).clamp(0.3, 1.2), light);
            }
        }
        scene.pop_clip();
    }
}

fn aurora(scene: &mut Scene, r: Rect) {
    let colors = [0x0B1026, 0x1D8A8A, 0x5B3FD6, 0xE0569B, 0x12204F].map(Color::hex);
    scene.mesh_gradient(r, 0.0, &colors, 3.4);
}

/// Straight lines and plain shapes, as in a printed poster.
fn print(scene: &mut Scene, r: Rect) {
    scene.fill(r, 0.0, Color::hex(0xF4EFE6));
    let (step, ink) = (28.0, Color::hex(0x1B2A41).alpha(0.16));
    for i in 0..(r.w / step) as usize + 1 {
        scene.fill(rect(r.x + i as f32 * step, r.y, 1.0, r.h), 0.0, ink);
    }
    for i in 0..(r.h / step) as usize + 1 {
        scene.fill(rect(r.x, r.y + i as f32 * step, r.w, 1.0), 0.0, ink);
    }
    let dots = [(0.40, 0.44, 0.44, 0xE4572E), (0.74, 0.28, 0.24, 0xF3A712), (0.80, 0.62, 0.36, 0x17A398)];
    for (x, y, part, color) in dots {
        let dot = Rect::from_center_size(pt(r.x + r.w * x, r.y + r.h * y), Size::square(r.w.min(r.h) * part));
        scene.fill(dot, Corners::CAPSULE, Color::hex(color));
    }
}
