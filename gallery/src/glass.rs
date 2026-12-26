//! A playground for the material itself.

use liquid_rust::*;

use crate::Gallery;
use crate::wallpaper::{Backdrop, Wallpaper};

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
    merge: f32,
    show_panel: bool,
    playing: bool,
}
impl Default for State {
    fn default() -> Self {
        let g = GlassStyle::CLEAR;
        State {
            wallpaper: Wallpaper::Dunes,
            material: Material::Clear,
            blur: g.blur,
            thickness: 40.0,
            bezel: 26.0,
            dispersion: 0.5,
            merge: 44.0,
            show_panel: true,
            playing: true,
        }
    }
}
impl State {
    fn style(&self, cx: &ViewCx) -> GlassStyle {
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
            ..base
        }
    }
}

/// Fills the whole window, so that the sidebar is glass over it as well.
pub fn behind(app: &Gallery) -> El<Gallery> {
    Backdrop(app.glass.wallpaper).el()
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
    let stage = layers((
        Lenses { style: s.style(cx), merge: s.merge },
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
    let line = |label: &'static str, control: El<Gallery>| {
        row((text(label).footnote().medium().width(74.0), control.flex(1.0))).gap(8.0)
    };
    let sliders = [
        line("Blur", slider(0.0..=24.0, s.blur).label("Blur").on_change(|a: &mut Gallery, v, _| a.glass.blur = v).el()),
        line(
            "Thickness",
            slider(0.0..=90.0, s.thickness)
                .label("Thickness")
                .on_change(|a: &mut Gallery, v, _| a.glass.thickness = v)
                .el(),
        ),
        line("Rim", slider(4.0..=60.0, s.bezel).label("Rim").on_change(|a: &mut Gallery, v, _| a.glass.bezel = v).el()),
        line(
            "Rainbow",
            slider(0.0..=1.0, s.dispersion)
                .label("Rainbow")
                .on_change(|a: &mut Gallery, v, _| a.glass.dispersion = v)
                .el(),
        ),
        line(
            "Merging",
            slider(0.0..=90.0, s.merge).label("Merging").on_change(|a: &mut Gallery, v, _| a.glass.merge = v).el(),
        ),
    ];
    let materials = [(Material::Clear, "Clear"), (Material::Regular, "Regular"), (Material::Tinted, "Tinted")];
    let material = segmented(materials, s.material).label("Material").on_change(|a: &mut Gallery, m, _| {
        a.glass.material = m;
        a.glass.blur = if m == Material::Clear { GlassStyle::CLEAR.blur } else { GlassStyle::LIGHT.blur };
    });
    let columns = if cx.is_compact() { 1 } else { 2 };
    column((material.fill_width(), grid_columns(columns, (24.0, 6.0), sliders)))
        .gap(12.0)
        .items(Align::Stretch)
        .control_size(ControlSize::Small)
        .padding(16.0)
        .max_width(560.0)
        .glass(26.0)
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
    row((
        transport.gap(6.0).direction(LayoutDirection::LeftToRight),
        divider().vertical(),
        column((text("Refraction").footnote().semibold(), text("Drag the lenses").caption().secondary())).gap(0.0),
        icon_button(icons::HEART, "Like").plain(),
    ))
    .gap(6.0)
    .foreground(cx.theme.colors.label)
    .padding((14.0, 8.0))
    .glass(Corners::CAPSULE)
}

/// Two pieces of glass that can be dragged and flow into each other.
struct Lenses {
    style: GlassStyle,
    merge: f32,
}
impl_view!(Lenses);

pub struct LensState {
    /// Centres, relative to the size of the stage.
    at: [Point; 2],
    shown: [Animated<Point>; 2],
    lift: Animated<f32>,
    held: Option<(usize, Point)>,
}
impl Default for LensState {
    fn default() -> Self {
        LensState {
            at: [pt(0.44, 0.34), pt(0.62, 0.40)],
            shown: Default::default(),
            lift: Default::default(),
            held: None,
        }
    }
}
const LENSES: [Size; 2] = [Size { w: 210.0, h: 150.0 }, Size { w: 130.0, h: 130.0 }];

impl LensState {
    fn rect(&self, i: usize, r: Rect) -> Rect {
        Rect::from_center_size(pt(r.x + self.at[i].x * r.w, r.y + self.at[i].y * r.h), LENSES[i])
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
        let shapes = [0, 1].map(|i| {
            let held = st.held.is_some_and(|h| h.0 == i);
            // The stage may be resized at any time, so positions are animated relative to it.
            let spring = if held { Spring::INTERACTIVE } else { Spring::SMOOTH };
            let at = st.at[i];
            let c = cx.animate(&mut st.shown[i], at, spring);
            let grow = if held { 1.0 + 0.06 * lift } else { 1.0 };
            let s = LENSES[i];
            let rect = Rect::from_center_size(pt(r.x + c.x * r.w, r.y + c.y * r.h), size(s.w * grow, s.h * grow));
            GlassShape { rect, radii: if i == 0 { Corners::all(44.0) } else { Corners::CAPSULE } }
        });
        cx.scene.glass(Glass::merged(shapes.to_vec(), self.merge, self.style));
    }
    fn event(&mut self, st: &mut LensState, cx: &mut EventCx<S>, e: &Event) {
        let r = cx.bounds();
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                if let Some(i) = [1, 0].into_iter().find(|i| st.rect(*i, r).contains(p.pos)) {
                    st.held = Some((i, p.pos - st.rect(i, r).center()));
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
