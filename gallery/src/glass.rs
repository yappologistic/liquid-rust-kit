//! A playground for the material itself.

use liquid_rust::*;

use crate::Gallery;
use crate::wallpaper::{Wallpaper, backdrop};

#[derive(Clone, Copy, PartialEq)]
enum Material {
    Regular,
    Clear,
    Tinted,
}

pub struct State {
    wallpaper: Wallpaper,
    material: Material,
    blur: f32,
    thickness: f32,
    bezel: f32,
    dispersion: f32,
    rim: f32,
    merge: f32,
    show_panel: bool,
    playing: bool,
    liked: bool,
}
impl Default for State {
    fn default() -> Self {
        let g = GlassStyle::CLEAR;
        State {
            wallpaper: Wallpaper::Dunes,
            material: Material::Clear,
            blur: g.blur,
            thickness: 58.0,
            bezel: 34.0,
            dispersion: 0.6,
            rim: g.rim,
            merge: 44.0,
            show_panel: true,
            playing: false,
            liked: true,
        }
    }
}
impl State {
    fn style(&self, cx: &ViewCx) -> GlassStyle {
        if cx.theme.reduce_transparency {
            // Solid pieces lie beneath the words, so these have to be readable on them.
            let colors = cx.theme.with_appearance(self.wallpaper.appearance()).colors;
            let solid = if self.wallpaper == Wallpaper::Print { colors.surface } else { colors.blue };
            // More light on the rim makes up for what does not shine through.
            return GlassStyle {
                bezel: self.bezel,
                rim: self.rim * 2.5,
                edge: 0.2,
                ..cx.theme.glass.tinted(solid, 1.0)
            };
        }
        let base = match self.material {
            Material::Regular => cx.theme.glass,
            Material::Clear => cx.theme.glass_clear,
            Material::Tinted => cx.theme.glass.tinted(cx.theme.colors.accent, 0.5),
        };
        GlassStyle {
            blur: self.blur,
            thickness: self.thickness,
            bezel: self.bezel,
            dispersion: self.dispersion,
            rim: self.rim,
            ..base
        }
    }
}

/// Fills the whole window, so that the sidebar is glass over it as well.
pub fn behind(app: &Gallery) -> El<Gallery> {
    backdrop(app.glass.wallpaper)
}

pub fn view(app: &Gallery, cx: &ViewCx) -> El<Gallery> {
    let s = &app.glass;
    let bar = crate::bar(app, cx).inline_title().appearance(s.wallpaper.appearance()).trailing(toolbar_group((
        toolbar_button(icons::IMAGE, "Next wallpaper").on_press(|app: &mut Gallery, _| {
            app.glass.wallpaper = match app.glass.wallpaper {
                Wallpaper::Dunes => Wallpaper::Aurora,
                Wallpaper::Aurora => Wallpaper::Print,
                Wallpaper::Print => Wallpaper::Dunes,
            }
        }),
        toolbar_button(icons::SETTINGS_2, "Show optics")
            .on_press(|app: &mut Gallery, _| app.glass.show_panel = !app.glass.show_panel),
    )));
    let words = Lettering(if s.wallpaper == Wallpaper::Print { Color::hex(0x1B2A41) } else { Color::WHITE }).el();
    let lenses = Lenses { style: s.style(cx), merge: s.merge, drift: s.playing }.el();
    let (below, above) = if cx.theme.reduce_transparency { (lenses, words) } else { (words, lenses) };
    let stage = layers((
        below,
        above,
        safe_area(
            column((spacer(), s.show_panel.then(|| optics(s, cx)), player(s, cx)))
                .gap(12.0)
                .items(Align::Center)
                .padding(16.0)
                .fill(),
        ),
    ));
    fixed_page(bar, stage).margin(0.0).el()
}

fn optics(s: &State, cx: &ViewCx) -> El<Gallery> {
    let solid = cx.theme.reduce_transparency;
    let line = |label: &'static str, range, value, set: fn(&mut State, f32)| {
        let control = slider(range, value).label(label).on_change(move |a: &mut Gallery, v, _| set(&mut a.glass, v));
        let useless = solid && ["Blur", "Thickness", "Rainbow"].contains(&label);
        row((text(label).footnote().medium().width(66.0), control.flex(1.0))).gap(8.0).disabled(useless)
    };
    let sliders = [
        line("Blur", 0.0..=24.0, s.blur, |s, v| s.blur = v),
        line("Thickness", 0.0..=90.0, s.thickness, |s, v| s.thickness = v),
        line("Edge", 4.0..=60.0, s.bezel, |s, v| s.bezel = v),
        line("Rainbow", 0.0..=1.0, s.dispersion, |s, v| s.dispersion = v),
        line("Light", 0.0..=1.5, s.rim, |s, v| s.rim = v),
        line("Merging", 0.0..=90.0, s.merge, |s, v| s.merge = v),
    ];
    let materials = [(Material::Clear, "Clear"), (Material::Regular, "Regular"), (Material::Tinted, "Tinted")];
    let material = segmented(materials, s.material).label("Material").on_change(|a: &mut Gallery, m, _| {
        a.glass.material = m;
        a.glass.blur = if m == Material::Clear { GlassStyle::CLEAR.blur } else { GlassStyle::LIGHT.blur };
    });
    let material = if solid {
        text("Glass is solid because transparency is reduced.").footnote().secondary().center().el()
    } else {
        material.fill_width()
    };
    let columns = if cx.is_compact() { 1 } else { 2 };
    column((material, grid_columns(columns, (24.0, 6.0), sliders)))
        .gap(12.0)
        .items(Align::Stretch)
        .control_size(ControlSize::Small)
        .padding(16.0)
        .max_width(560.0)
        // The glass of panels hides more of what is behind small text and thin lines.
        .glass_style(cx.theme.glass_panel, 26.0)
}

/// Controls on glass, as in a media player.
fn player(s: &State, cx: &ViewCx) -> El<Gallery> {
    let play = if s.playing { (icons::PAUSE, "Pause") } else { (icons::PLAY, "Play") };
    // These buttons look the same everywhere, whichever way the interface runs.
    let transport = row((
        icon_button(icons::SKIP_BACK, "Previous").plain(),
        icon_button(play.0, play.1).plain().on_press(|a: &mut Gallery, _| a.glass.playing = !a.glass.playing),
        icon_button(icons::SKIP_FORWARD, "Next").plain(),
    ));
    let cover = backdrop(s.wallpaper).size(34.0, 34.0).clip(8.0);
    let like = icon_button(icons::HEART, "Like").plain().on_press(|a: &mut Gallery, _| a.glass.liked = !a.glass.liked);
    row((
        cover,
        column((text("Slow light").footnote().semibold(), text("The Dunes").caption().secondary())).gap(0.0),
        divider().vertical().height(26.0),
        transport.gap(2.0).direction(LayoutDirection::LeftToRight),
        like.foreground(if s.liked { cx.theme.colors.pink } else { cx.theme.colors.label }),
    ))
    .gap(10.0)
    .foreground(cx.theme.colors.label)
    .padding((8.0, 8.0))
    .glass(Corners::CAPSULE)
}

/// Large words, since nothing shows better what glass does to light.
struct Lettering(Color);
impl_view!(Lettering);

impl<S: 'static> Widget<S> for Lettering {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let style = TextStyle::new((r.w * 0.15).clamp(54.0, 200.0), 800.0).line_height(0.98).tracking(-2.0);
        let words = cx.text("Drag\nthe glass", &style, TextOptions { align: TextAlign::Center, ..Default::default() });
        let at = pt(r.center().x - words.size().w / 2.0, r.y + r.h * 0.29 - words.size().h / 2.0);
        cx.scene.text(&words, at, self.0);
    }
}

/// Two pieces of glass that can be dragged and flow into each other.
struct Lenses {
    style: GlassStyle,
    merge: f32,
    /// Whether they float about by themselves.
    drift: bool,
}
impl_view!(Lenses);

pub struct LensState {
    /// Centres, relative to the size of the stage.
    at: [Point; 2],
    shown: [Animated<Point>; 2],
    /// Where they were last drawn.
    rects: [Rect; 2],
    lift: Animated<f32>,
    drift: [Animated<f32>; 2],
    held: Option<(usize, Point)>,
}
impl Default for LensState {
    fn default() -> Self {
        LensState {
            at: [pt(0.35, 0.31), pt(0.65, 0.42)],
            shown: Default::default(),
            rects: [Rect::ZERO; 2],
            lift: Default::default(),
            drift: Default::default(),
            held: None,
        }
    }
}

impl<S: 'static> Widget<S> for Lenses {
    type State = LensState;
    fn layout(&mut self, _: &mut LensState, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, st: &mut LensState, cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let lift = cx.animate(&mut st.lift, st.held.is_some() as u8 as f32, Spring::BOUNCY);
        let drifts = self.drift && !cx.theme().reduce_motion;
        if drifts {
            cx.request_endless_frame();
        }
        let scale = (r.w / 800.0).clamp(0.7, 1.6);
        for (i, wanted) in [size(250.0, 170.0), size(150.0, 150.0)].into_iter().enumerate() {
            let held = st.held.is_some_and(|h| h.0 == i);
            // The stage may be resized at any time, so positions are animated relative to it.
            let spring = if held { Spring::INTERACTIVE } else { Spring::SMOOTH };
            let c = cx.animate(&mut st.shown[i], st.at[i], spring);
            let way = cx.animate(&mut st.drift[i], (drifts && !held) as u8 as f32, Spring::new(0.8, 1.0));
            let t = cx.now() as f32 * 0.8 + i as f32 * 2.0;
            let c = pt(c.x + t.cos() * 0.09 * way, c.y + (t * 1.3).sin() * 0.07 * way);
            let grow = scale * if held { 1.0 + 0.06 * lift } else { 1.0 };
            let size = size(wanted.w * grow, wanted.h * grow);
            st.rects[i] = Rect::from_center_size(pt(r.x + c.x * r.w, r.y + c.y * r.h), size);
        }
        let shapes = [(0, Corners::all(52.0 * scale)), (1, Corners::CAPSULE)];
        let shapes = shapes.map(|(i, radii)| GlassShape { rect: st.rects[i], radii });
        // Small pieces are thinner too, or nothing could be read through them.
        let style = GlassStyle {
            bezel: self.style.bezel * scale.min(1.0),
            thickness: self.style.thickness * scale.min(1.0),
            ..self.style
        };
        cx.scene.glass(Glass::merged(shapes.to_vec(), self.merge, style));
    }
    fn event(&mut self, st: &mut LensState, cx: &mut EventCx<S>, e: &Event) {
        let r = cx.bounds();
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                if let Some(i) = [1, 0].into_iter().find(|i| st.rects[*i].contains(p.pos)) {
                    st.held = Some((i, p.pos - st.rects[i].center()));
                    cx.lock_pointer();
                    cx.stop();
                    cx.request_frame();
                }
            }
            Event::PointerMove(p) => {
                if let Some((i, grab)) = st.held {
                    let c = p.pos - grab - r.origin();
                    st.at[i] = pt((c.x / r.w).clamp(0.0, 1.0), (c.y / r.h).clamp(0.0, 1.0));
                    cx.request_frame();
                }
            }
            Event::PointerUp(_) | Event::PointerCancel => {
                st.held = None;
                cx.request_frame();
            }
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}
