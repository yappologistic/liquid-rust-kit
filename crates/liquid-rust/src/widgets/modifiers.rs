//! Widgets behind the modifiers on [`View`](crate::View).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use crate::{
    AccessCx, Action, Align, Animated, Color, Constraints, Corners, Edge, Env, Event, EventCx, Glass, GlassStyle,
    Insets, LayoutCx, OnChange, Paint, PaintCx, Point, PointerButton, Shortcut, Size, Spring, Widget, pt, size,
};

pub(crate) struct Empty;
impl<S: 'static> Widget<S> for Empty {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.clamp(Size::ZERO)
    }
}

pub(crate) struct Padding(pub Insets);
impl<S: 'static> Widget<S> for Padding {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let (w, h) = (self.0.horizontal(), self.0.vertical());
        let s = cx.layout_child(0, c.shrink(w, h));
        cx.place_child(0, pt(self.0.left, self.0.top));
        let b = cx.child_baseline(0).map(|b| b + self.0.top);
        cx.set_baseline(b);
        c.clamp(size(s.w + w, s.h + h))
    }
}

#[derive(Default)]
pub(crate) struct Frame {
    pub min_w: Option<f32>,
    pub max_w: Option<f32>,
    pub min_h: Option<f32>,
    pub max_h: Option<f32>,
    pub fill_w: bool,
    pub fill_h: bool,
}
impl<S: 'static> Widget<S> for Frame {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        // An explicit size beats the parent's minimum but never its maximum.
        let axis = |lo: f32, hi: f32, min: Option<f32>, max: Option<f32>, fill: bool| {
            let hi2 = max.map_or(hi, |m| m.min(hi));
            let mut lo2 = min.map_or(lo, |m| if max.is_some() { m } else { m.max(lo) }).min(hi2);
            if fill && hi2.is_finite() {
                lo2 = hi2;
            }
            (lo2, hi2)
        };
        let (lw, hw) = axis(c.min.w, c.max.w, self.min_w, self.max_w, self.fill_w);
        let (lh, hh) = axis(c.min.h, c.max.h, self.min_h, self.max_h, self.fill_h);
        cx.layout_stacked(Constraints::new(size(lw, lh), size(hw, hh)))
    }
}

pub(crate) struct Position {
    pub h: Align,
    pub v: Align,
}
impl<S: 'static> Widget<S> for Position {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let mut inner = c.loose();
        if self.h == Align::Stretch && c.max.w.is_finite() {
            inner.min.w = c.max.w;
        }
        if self.v == Align::Stretch && c.max.h.is_finite() {
            inner.min.h = c.max.h;
        }
        let s = cx.layout_child(0, inner);
        let own = c.biggest_or(s);
        let at = |a: Align, own: f32, s: f32| match a {
            Align::Center => ((own - s) / 2.0).round(),
            Align::End => own - s,
            _ => 0.0,
        };
        cx.place_child(0, pt(at(self.h, own.w, s.w), at(self.v, own.h, s.h)));
        own
    }
}

pub(crate) struct Opacity(pub f32);
impl<S: 'static> Widget<S> for Opacity {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        cx.scene.push_opacity(self.0);
        cx.paint_children();
        cx.scene.pop_opacity();
    }
}

pub(crate) struct Offset(pub Point);
impl<S: 'static> Widget<S> for Offset {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let s = cx.layout_child(0, c);
        cx.place_child(0, self.0);
        s
    }
}

/// Which material a glass surface uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlassKind {
    /// Bars, menus and controls.
    Regular,
    /// Sheets, sidebars and other large areas.
    Panel,
    /// Over photos and video. It hides next to nothing, so what stands on it can only be read
    /// if the picture is calm there, or darkened.
    Clear,
    /// A recipe of your own.
    Custom(GlassStyle),
}
impl GlassKind {
    /// The recipe for the theme in `env`.
    pub fn style(self, env: &Env) -> GlassStyle {
        match self {
            GlassKind::Regular => env.theme.glass,
            GlassKind::Panel => env.theme.glass_panel,
            GlassKind::Clear => env.theme.glass_clear,
            GlassKind::Custom(s) => s,
        }
    }
}

/// A drop shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// Usually black with little alpha.
    pub color: Color,
    /// How soft it is.
    pub blur: f32,
    /// How far down it falls.
    pub y: f32,
}
impl Shadow {
    /// Barely lifted, for cards.
    pub const SOFT: Shadow = Shadow { color: Color::black(0.08), blur: 8.0, y: 2.0 };
    /// Clearly floating.
    pub const RAISED: Shadow = Shadow { color: Color::black(0.20), blur: 22.0, y: 10.0 };
}

/// What to draw behind a view. Used with [`View::decor`](crate::View::decor).
#[derive(Clone, Debug)]
pub struct Decor {
    radius: Corners,
    fill: Option<Paint>,
    border: Option<(f32, Color)>,
    shadow: Option<Shadow>,
    glass: Option<GlassKind>,
    clip: bool,
    /// Weakens the shadow of glass that rests beside content rather than above it.
    pub(crate) resting: bool,
}
impl Decor {
    /// Nothing yet, in a shape with these corners.
    pub fn new(radius: impl Into<Corners>) -> Self {
        Decor {
            radius: radius.into(),
            fill: None,
            border: None,
            shadow: None,
            glass: None,
            clip: false,
            resting: false,
        }
    }
    /// Fills the shape with a colour or gradient.
    pub fn fill(mut self, p: impl Into<Paint>) -> Self {
        self.fill = Some(p.into());
        self
    }
    /// Draws a line just inside the edge.
    pub fn border(mut self, width: f32, c: Color) -> Self {
        self.border = Some((width, c));
        self
    }
    /// Lets the shape cast a shadow.
    pub fn shadow(mut self, s: Shadow) -> Self {
        self.shadow = Some(s);
        self
    }
    /// Makes the shape a piece of glass.
    pub fn glass(mut self, g: GlassKind) -> Self {
        self.glass = Some(g);
        self
    }
    pub(crate) fn radius(&self) -> Corners {
        self.radius
    }
    /// Cuts off children outside the shape.
    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }
}
impl<S: 'static> Widget<S> for Decor {
    type State = ();
    fn env(&self, env: &mut Env) {
        env.on_glass |= self.glass.is_some();
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        if let Some(s) = self.shadow {
            cx.scene.shadow(r, self.radius, s.blur, pt(0.0, s.y), s.color, true);
        }
        if let Some(g) = self.glass {
            let mut style = g.style(cx.env());
            if self.resting && !cx.theme().is_dark() {
                style.shadow = style.shadow.fade(0.45);
            }
            cx.scene.glass(Glass::new(r, self.radius, style));
        }
        if let Some(f) = &self.fill {
            cx.scene.fill(r, self.radius, f.clone());
        }
        if self.clip {
            cx.scene.push_clip(r, self.radius.tl);
        }
        cx.paint_children();
        if self.clip {
            cx.scene.pop_clip();
        }
        if let Some((w, c)) = self.border {
            cx.scene.stroke(r, self.radius, w, c);
        }
    }
    fn hit_test(&self) -> bool {
        self.fill.is_some() || self.glass.is_some()
    }
    fn clips(&self) -> bool {
        self.clip
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        // A press on a floating surface must not reach what it covers.
        if self.glass.is_some() && matches!(e, Event::PointerDown(_)) {
            cx.stop();
        }
    }
}

pub(crate) struct EdgeFade(pub Edge);
impl<S: 'static> Widget<S> for EdgeFade {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let tint = cx.theme().colors.background;
        let r = cx.bounds();
        let amount = if cx.theme().reduce_transparency { 1.0 } else { 0.72 };
        cx.scene.edge_blur(r, self.0, 7.0, tint.alpha(amount));
        cx.paint_children();
    }
}

#[derive(Default)]
pub(crate) struct Pressed(bool);
pub(crate) struct Tap<S: 'static> {
    pub action: Action<S>,
    pub clicks: u32,
}
impl<S: 'static> Tap<S> {
    /// Whether it is a button of its own. The keys that open a row belong to the list.
    fn by_keys(&self, env: &Env) -> bool {
        self.clicks == 1 || !env.row
    }
}
impl<S: 'static> Widget<S> for Tap<S> {
    type State = Pressed;
    fn event(&mut self, st: &mut Pressed, cx: &mut EventCx<S>, e: &Event) {
        if cx.is_disabled() {
            st.0 = false;
            return;
        }
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary && p.clicks % self.clicks == 0 => {
                st.0 = true;
                cx.capture_pointer();
                cx.core.soft_press = true;
                cx.stop();
            }
            Event::PointerUp(p) => {
                if std::mem::take(&mut st.0) && cx.bounds().contains(p.pos) {
                    // The arrow keys go on from here.
                    if cx.env().grid && !cx.env().row && !p.touch && cx.holds_no_stops() {
                        cx.focus();
                    }
                    cx.emit(&self.action);
                }
            }
            Event::PointerCancel => st.0 = false,
            Event::KeyDown(k) if k.is_activation() && cx.is_focused() => {
                cx.stop();
                if !k.repeat {
                    cx.emit(&self.action);
                }
            }
            Event::Activate => cx.emit(&self.action),
            _ => {}
        }
    }
    fn paint(&mut self, _: &mut Pressed, cx: &mut PaintCx<S>) {
        cx.paint_children();
        cx.focus_ring(cx.bounds(), 8.0);
    }
    fn access(&self, _: &Pressed, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = self.by_keys(&cx.node.env).then(|| cx.node(accesskit::Role::Button, ""))?;
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable_alone(&self, _: &Pressed, env: &Env) -> bool {
        self.by_keys(env) && !env.disabled
    }
}

pub(crate) struct Hover<S: 'static>(pub OnChange<S, bool>);
impl<S: 'static> Widget<S> for Hover<S> {
    type State = ();
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerEnter => cx.change(&self.0, true),
            Event::PointerLeave => cx.change(&self.0, false),
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}

pub(crate) struct DropFiles<S: 'static>(pub OnChange<S, Vec<PathBuf>>);
impl<S: 'static> Widget<S> for DropFiles<S> {
    type State = Animated<f32>;
    fn paint(&mut self, lit: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        cx.paint_children();
        let over = cx.core.files_over && !cx.env().disabled;
        let t = cx.fade(lit, over as u8 as f32, Spring::SMOOTH);
        if t > 0.0 {
            let (r, c) = (cx.bounds().expand(-4.0), cx.env().tint);
            let radius = (r.h / 2.0).min(14.0);
            cx.scene.fill(r, radius, c.alpha(0.1 * t));
            cx.scene.stroke(r, radius, 3.0, c.alpha(t));
        }
    }
    fn event(&mut self, _: &mut Animated<f32>, cx: &mut EventCx<S>, e: &Event) {
        if let Event::FilesDropped(_, files) = e
            && !cx.is_disabled()
        {
            cx.stop();
            cx.change(&self.0, files.clone());
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}

pub(crate) struct OnShortcut<S: 'static>(pub Shortcut, pub Action<S>);
impl<S: 'static> Widget<S> for OnShortcut<S> {
    type State = ();
    fn build(&mut self, _: &mut (), cx: &mut crate::BuildCx<S>) {
        cx.shortcut(self.0.clone(), self.1.clone());
    }
}

pub(crate) struct Inert;
impl<S: 'static> Widget<S> for Inert {
    type State = ();
    fn inert(&self) -> bool {
        true
    }
}

pub(crate) struct EnvMod(pub Rc<dyn Fn(&mut Env)>);
impl<S: 'static> Widget<S> for EnvMod {
    type State = ();
    fn env(&self, env: &mut Env) {
        (self.0)(env)
    }
}

pub(crate) struct AccessLabel(pub String);
impl<S: 'static> Widget<S> for AccessLabel {
    type State = ();
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        cx.as_one();
        Some(cx.node(accesskit::Role::Group, self.0.clone()))
    }
}

/// Hides its children from input while set.
pub(crate) struct Cover(pub Rc<Cell<bool>>);
impl<S: 'static> Widget<S> for Cover {
    type State = ();
    fn inert(&self) -> bool {
        self.0.get()
    }
}
