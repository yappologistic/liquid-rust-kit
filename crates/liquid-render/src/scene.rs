//! A [`Scene`] is the flat, ordered list of things to draw in one frame.
//!
//! Glass elements refract whatever was added to the scene before them, so drawing
//! order is the only thing that decides what a piece of glass sees.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::light::{Grounds, Lights};
use crate::text::TextLayout;
use crate::{Color, Corners, Point, Rect, Size, Vec2, pt, rect};

/// How a shape is coloured.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    /// One colour everywhere.
    Solid(Color),
    /// Colours that flow into each other.
    Gradient(Gradient),
}
impl From<Color> for Paint {
    fn from(c: Color) -> Self {
        Paint::Solid(c)
    }
}
impl From<Gradient> for Paint {
    fn from(g: Gradient) -> Self {
        Paint::Gradient(g)
    }
}

/// The geometry of a [`Gradient`], in unit coordinates of the painted rectangle.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientKind {
    /// Along a line from `start` to `end`.
    Linear { start: Point, end: Point },
    /// `radius` is relative to the shorter side.
    Radial { center: Point, radius: f32 },
    /// Clockwise from `start` radians, where 0 points right.
    Conic { center: Point, start: f32 },
}

/// Up to eight colours that flow into each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// Where the colours go.
    pub kind: GradientKind,
    /// Up to eight `(offset, colour)` stops in increasing order.
    pub stops: Vec<(f32, Color)>,
}

impl Gradient {
    /// How many colours fit into one gradient.
    pub const MAX_STOPS: usize = 8;
    /// Spreads the colours evenly.
    pub fn new(kind: GradientKind, colors: &[Color]) -> Self {
        let n = colors.len().saturating_sub(1).max(1) as f32;
        let stops = colors.iter().enumerate().map(|(i, c)| (i as f32 / n, *c)).collect();
        Gradient { kind, stops }
    }
    /// From top to bottom.
    pub fn vertical(colors: &[Color]) -> Self {
        Self::new(GradientKind::Linear { start: pt(0.0, 0.0), end: pt(0.0, 1.0) }, colors)
    }
    /// From left to right.
    pub fn horizontal(colors: &[Color]) -> Self {
        Self::new(GradientKind::Linear { start: pt(0.0, 0.0), end: pt(1.0, 0.0) }, colors)
    }
    /// From the top left to the bottom right.
    pub fn diagonal(colors: &[Color]) -> Self {
        Self::new(GradientKind::Linear { start: pt(0.0, 0.0), end: pt(1.0, 1.0) }, colors)
    }
    /// From the centre to the edge.
    pub fn radial(colors: &[Color]) -> Self {
        Self::new(GradientKind::Radial { center: pt(0.5, 0.5), radius: 0.5 }, colors)
    }
    /// Once around the centre, clockwise from the top.
    pub fn conic(colors: &[Color]) -> Self {
        Self::new(GradientKind::Conic { center: pt(0.5, 0.5), start: -std::f32::consts::FRAC_PI_2 }, colors)
    }
    /// With left and right swapped.
    pub fn mirrored(mut self) -> Self {
        self.kind = match self.kind {
            GradientKind::Linear { start, end } => {
                GradientKind::Linear { start: start.mirrored(1.0), end: end.mirrored(1.0) }
            }
            GradientKind::Radial { center, radius } => GradientKind::Radial { center: center.mirrored(1.0), radius },
            GradientKind::Conic { center, start } => {
                // It would have to run anticlockwise, so the colours change places instead.
                self.stops = self.stops.iter().rev().map(|(o, c)| (1.0 - o, *c)).collect();
                GradientKind::Conic { center: center.mirrored(1.0), start: std::f32::consts::PI - start }
            }
        };
        self
    }
}

/// The optical recipe for a piece of glass. Lengths are logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassStyle {
    /// Standard deviation of the backdrop blur.
    pub blur: f32,
    /// Width of the curved rim that bends light.
    pub bezel: f32,
    /// Optical thickness. Larger values displace the backdrop further at the rim.
    pub thickness: f32,
    /// Colour fringing at the rim, `0..=1`.
    pub dispersion: f32,
    /// How vivid the backdrop is behind the glass. 1 leaves it as it is.
    pub saturation: f32,
    /// Colour mixed over the backdrop, using its alpha as the amount.
    pub tint: Color,
    /// How little of a backdrop that fights against the tint comes through, which keeps labels
    /// readable over any content. `0..=1`, where 0 lets everything through.
    pub adapt: f32,
    /// Brightness of the light catching the rim.
    pub rim: f32,
    /// Darkness of the hairline that separates light glass from light content. Negative
    /// values draw a light one, for dark glass on dark content.
    pub edge: f32,
    /// Colour of the shadow beneath the glass.
    pub shadow: Color,
    /// How soft the shadow is.
    pub shadow_blur: f32,
    /// How far down the shadow falls.
    pub shadow_y: f32,
}

impl GlassStyle {
    /// Everyday glass for light interfaces.
    pub const LIGHT: GlassStyle = GlassStyle {
        blur: 5.0,
        bezel: 14.0,
        thickness: 26.0,
        dispersion: 0.25,
        saturation: 1.5,
        tint: Color::white(0.56),
        adapt: 0.55,
        rim: 0.95,
        edge: 0.16,
        shadow: Color::black(0.13),
        shadow_blur: 8.0,
        shadow_y: 2.5,
    };
    /// Everyday glass for dark interfaces.
    pub const DARK: GlassStyle = GlassStyle {
        tint: Color::rgba(0.21, 0.21, 0.23, 0.55),
        adapt: 0.68,
        rim: 0.5,
        edge: 0.0,
        shadow: Color::black(0.32),
        ..GlassStyle::LIGHT
    };
    /// Highly transparent glass for media. Needs bold content on top.
    pub const CLEAR: GlassStyle = GlassStyle {
        blur: 0.8,
        dispersion: 0.4,
        saturation: 1.15,
        tint: Color::white(0.07),
        adapt: 0.0,
        rim: 0.8,
        ..GlassStyle::LIGHT
    };
    /// Colours the glass, as prominent buttons do.
    pub fn tinted(mut self, c: Color, amount: f32) -> Self {
        self.tint = c.alpha(amount);
        self.adapt = 0.0;
        // As much light as on clear glass would make the edge look blurred.
        self.rim *= 0.6;
        self
    }
    /// The same glass without a shadow.
    pub fn no_shadow(mut self) -> Self {
        self.shadow = Color::TRANSPARENT;
        self
    }
    /// Scales every length, for glass that is itself being scaled.
    pub fn scaled(mut self, k: f32) -> Self {
        self.bezel *= k;
        self.thickness *= k;
        self.shadow_blur *= k;
        self.shadow_y *= k;
        self
    }
    /// The look between this one and `o`, for glass that turns into other glass.
    pub fn mix(&self, o: &GlassStyle, t: f32) -> Self {
        let f = |a: f32, b: f32| a + (b - a) * t;
        GlassStyle {
            blur: f(self.blur, o.blur),
            bezel: f(self.bezel, o.bezel),
            thickness: f(self.thickness, o.thickness),
            dispersion: f(self.dispersion, o.dispersion),
            saturation: f(self.saturation, o.saturation),
            tint: self.tint.mix(o.tint, t),
            adapt: f(self.adapt, o.adapt),
            rim: f(self.rim, o.rim),
            edge: f(self.edge, o.edge),
            shadow: self.shadow.mix(o.shadow, t),
            shadow_blur: f(self.shadow_blur, o.shadow_blur),
            shadow_y: f(self.shadow_y, o.shadow_y),
        }
    }
    /// The look of glass with the opacity `o`, and how much of what is behind it that
    /// replaces. Glass does not fade in like a picture, which would leave the sharp backdrop
    /// shining through. It takes shape: its blur, bending and colour grow.
    pub(crate) fn emerging(mut self, o: f32) -> (Self, f32) {
        let o = o.clamp(0.0, 1.0);
        let cover = (o * 3.0).min(1.0);
        let k = if cover > 0.0 { o / cover } else { 0.0 };
        let less = |c: Color| c.alpha(c.a * k);
        self.blur *= k;
        self.thickness *= k;
        self.saturation = 1.0 + (self.saturation - 1.0) * k;
        self.tint = less(self.tint);
        self.adapt *= k;
        self.rim *= k;
        self.edge *= k;
        self.shadow = less(self.shadow);
        (self, cover)
    }
}

/// One rounded rectangle that belongs to a [`Glass`] body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassShape {
    /// Where it is.
    pub rect: Rect,
    /// How round its corners are.
    pub radii: Corners,
}

/// A body of glass made of one or more shapes that flow together when close.
#[derive(Clone, Debug, PartialEq)]
pub struct Glass {
    /// The shapes, which look like one body where they are close.
    pub shapes: Vec<GlassShape>,
    /// What the glass looks like.
    pub style: GlassStyle,
    /// Distance at which neighbouring shapes start to merge.
    pub merge: f32,
    /// A soft light inside the glass, used for touch feedback: position, radius, intensity.
    pub glow: Option<(Point, f32, f32)>,
    /// How large what is behind it looks, seen from its middle, where 1 is natural size.
    pub magnify: f32,
    /// 0 for glass that is not there yet, 1 for all of it.
    pub opacity: f32,
}

impl Glass {
    /// Glass with one shape.
    pub fn new(rect: Rect, radii: impl Into<Corners>, style: GlassStyle) -> Self {
        Glass {
            shapes: vec![GlassShape { rect, radii: radii.into() }],
            style,
            merge: 0.0,
            glow: None,
            magnify: 1.0,
            opacity: 1.0,
        }
    }
    /// Glass with several shapes, which flow together when they are closer than `merge`.
    pub fn merged(shapes: Vec<GlassShape>, merge: f32, style: GlassStyle) -> Self {
        Glass { shapes, style, merge, glow: None, magnify: 1.0, opacity: 1.0 }
    }
    /// Adds a soft light inside, as when a button is pressed. `intensity` goes from 0 to 1.
    pub fn glow(mut self, at: Point, radius: f32, intensity: f32) -> Self {
        self.glow = Some((at, radius, intensity));
        self
    }
    /// Makes what is behind it look this much larger, or smaller below 1, as a lens does.
    pub fn magnify(mut self, k: f32) -> Self {
        self.magnify = k;
        self
    }
    /// Shows only a part of the glass, for glass that comes or goes.
    pub fn opacity(mut self, o: f32) -> Self {
        self.opacity = o;
        self
    }
    /// The rectangle around all shapes.
    pub fn bounds(&self) -> Rect {
        self.shapes.iter().fold(Rect::ZERO, |a, s| a.union(&s.rect))
    }
}

/// The side of a rectangle. Left and right are swapped in a right-to-left interface.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}
impl Edge {
    /// With left and right swapped.
    pub fn mirrored(self) -> Self {
        match self {
            Edge::Left => Edge::Right,
            Edge::Right => Edge::Left,
            other => other,
        }
    }
}

/// Decoded pixels ready for drawing. Cloning is cheap.
#[derive(Clone, Debug)]
pub struct Image(pub(crate) Arc<ImageData>);

#[derive(Debug)]
pub(crate) struct ImageData {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    /// Non-premultiplied RGBA.
    pub rgba: Vec<u8>,
    /// Filled in when glass lies on it.
    pub lights: OnceLock<Lights>,
}

impl Image {
    /// Returns `None` if `rgba` is not exactly `width * height * 4` bytes or is empty.
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        Some(Image(Arc::new(ImageData { id, width, height, rgba, lights: OnceLock::new() })))
    }
    /// Decodes a PNG or JPEG file held in memory.
    ///
    /// That takes about a tenth of a second for the photo of a phone, so do it in
    /// `Cx::spawn` instead of in a callback. Everything after that is quick, because windows
    /// make a large picture ready for the graphics card on another thread, and show a rough
    /// version of it until then.
    pub fn decode(bytes: &[u8]) -> Result<Self, image::ImageError> {
        let i = image::load_from_memory(bytes)?.into_rgba8();
        let (w, h) = i.dimensions();
        Image::from_rgba(w, h, i.into_raw()).ok_or_else(|| {
            image::ImageError::Limits(image::error::LimitError::from_kind(image::error::LimitErrorKind::DimensionError))
        })
    }
    /// Its size in pixels.
    pub fn size(&self) -> Size {
        Size::new(self.0.width as f32, self.0.height as f32)
    }
    pub(crate) fn lights(&self) -> &Lights {
        self.0.lights.get_or_init(|| Lights::of(self.0.width, self.0.height, &self.0.rgba))
    }
    /// The pixels, row by row, in red, green, blue and alpha.
    pub fn rgba(&self) -> &[u8] {
        &self.0.rgba
    }
}
impl PartialEq for Image {
    fn eq(&self, o: &Self) -> bool {
        self.0.id == o.0.id
    }
}

/// How an image fills its rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentMode {
    /// Fills the rectangle and crops the overflow.
    #[default]
    Fill,
    /// Shows the whole image.
    Fit,
    /// Changes the proportions of the image to fill the rectangle exactly.
    Stretch,
}

/// A vector shape given as SVG path data in a square view box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Icon {
    /// What the icon is called at Lucide, such as `arrow-left`.
    pub name: &'static str,
    /// The outline, as in the `d` attribute of an SVG path.
    pub path: &'static str,
    /// Side length of the view box.
    pub view_box: u16,
}
impl Icon {
    /// Whether the icon points along the reading direction, such as an arrow back or a
    /// list, and so has to be turned round in a right-to-left interface. Goes by the
    /// [`name`](Icon::name). Signs for media playback, clocks, ticks and pictures of things
    /// look the same everywhere.
    pub fn is_directional(&self) -> bool {
        DIRECTIONAL.binary_search(&self.name).is_ok()
    }
    /// The lines of the icon in black, as a PNG file with `size` pixels on each side, for parts
    /// of the system that draw icons themselves. `turned` swaps left and right.
    #[doc(hidden)]
    pub fn png(&self, size: u32, turned: bool) -> Option<Vec<u8>> {
        let d = IconData { path: (*self).into(), view_box: self.view_box.into(), stroke: 2.0, mirrored: turned };
        let i = crate::atlas::draw_icon(&d, size as f32, size as f32 * 2.0)?;
        let mut all = image::RgbaImage::new(size, size);
        for (x, y, p) in all.enumerate_pixels_mut() {
            let (x, y) = (x as i32 - i.left, y as i32 - i.top);
            if (0..i.w as i32).contains(&x) && (0..i.h as i32).contains(&y) {
                p.0[3] = i.data[(y as u32 * i.w + x as u32) as usize];
            }
        }
        let mut png = Vec::new();
        let into = image::codecs::png::PngEncoder::new(&mut png);
        all.write_with_encoder(into).ok()?;
        Some(png)
    }
}
/// In alphabetical order. Leaves out what holds a tick, a digit, a clock or a magnifying
/// glass, which must not be turned round.
#[rustfmt::skip]
const DIRECTIONAL: &[&str] = &[
    "arrow-big-left", "arrow-big-left-dash", "arrow-big-right", "arrow-big-right-dash", "arrow-left",
    "arrow-left-from-line", "arrow-left-to-line", "arrow-right", "arrow-right-from-line", "arrow-right-to-line",
    "calendar-arrow-left", "calendar-arrow-right", "calendar-chevrons-left", "calendar-chevrons-right",
    "chevron-first", "chevron-last", "chevron-left", "chevron-right", "chevrons-left", "chevrons-right",
    "circle-arrow-left", "circle-arrow-right", "circle-chevron-left", "circle-chevron-right",
    "circle-chevrons-left", "circle-chevrons-right", "circle-list", "columns-2-plus-left", "columns-2-plus-right",
    "corner-down-left", "corner-down-right", "corner-left-down", "corner-left-up", "corner-right-down",
    "corner-right-up", "corner-up-left", "corner-up-right", "external-link", "forward", "house-arrow-left",
    "house-arrow-right", "layout-arrow-right", "layout-list", "layout-panel-left", "list", "list-chevrons-down-up",
    "list-chevrons-up-down", "list-collapse", "list-end", "list-indent-decrease", "list-indent-increase",
    "list-minus", "list-plus", "list-sort-ascending", "list-sort-descending", "list-start", "list-tree", "list-x",
    "list-x-corner", "log-in", "log-out", "mail-send", "message-circle-reply", "message-square-reply",
    "message-square-share", "move-left", "move-right", "package-arrow-bend-up-left", "panel-left",
    "panel-left-close", "panel-left-dashed", "panel-left-open", "panel-right", "panel-right-close",
    "panel-right-dashed", "panel-right-open", "panels-left-bottom", "panels-right-bottom", "panels-top-left",
    "pilcrow-left", "pilcrow-right", "redo", "redo-2", "redo-dot", "reply", "reply-all", "route-arrow-right",
    "send", "send-horizontal", "shield-arrow-right-enter", "square-arrow-left", "square-arrow-left-enter",
    "square-arrow-left-exit", "square-arrow-right", "square-arrow-right-enter", "square-arrow-right-exit",
    "square-chevron-left", "square-chevron-right", "square-chevrons-left", "square-chevrons-right", "square-list",
    "text-align-end", "text-align-justify-end", "text-align-justify-start", "text-align-start", "text-quote",
    "text-wrap", "toggle-left", "toggle-right", "trending-down", "trending-up", "undo", "undo-2", "undo-dot",
    "user-round-arrow-left", "volume", "volume-1", "volume-2", "volume-off", "volume-x",
];

/// A rounded rectangle that limits drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Round {
    pub rect: Rect,
    pub radius: f32,
}
impl Round {
    pub const NONE: Round = Round { rect: Rect::ZERO, radius: 0.0 };
    /// Whether all of `r` is inside, clear of the corners.
    pub fn holds(&self, r: &Rect) -> bool {
        // Corners start to bend before the radius does, and a circle inscribed in a square
        // leaves out less than 0.3 of its radius at each corner.
        let k = self.radius;
        self.rect.contains_rect(r)
            && (k <= 0.0
                || self.rect.expand_xy(-1.28 * k, 0.0).contains_rect(r)
                || self.rect.expand_xy(0.0, -1.28 * k).contains_rect(r)
                || self.rect.expand(-0.3 * k).contains_rect(r))
    }
}
/// The part of the window that may be drawn to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clip {
    /// What all areas around have in common, without their corners.
    pub rect: Rect,
    /// Those whose corners matter in there, from the outside in. The rest are `Round::NONE`.
    pub rounds: [Round; Clip::LEVELS],
}
impl Clip {
    pub const LEVELS: usize = 3;
    pub fn new(rect: Rect) -> Self {
        Clip { rect, rounds: [Round::NONE; Clip::LEVELS] }
    }
    pub fn rounds(&self) -> impl Iterator<Item = &Round> {
        self.rounds.iter().take_while(|r| r.radius > 0.0)
    }
    /// What is left of it inside of `new`.
    fn within(&self, new: Round) -> Self {
        let mut c = Clip::new(self.rect.intersect(&new.rect));
        let mut n = 0;
        for r in self.rounds().copied().chain([new]).filter(|r| r.radius > 0.0 && !r.holds(&c.rect)) {
            // Of two that fill the same place, the rounder one counts.
            if let Some(same) = c.rounds[..n].iter_mut().find(|o| o.rect == r.rect) {
                same.radius = same.radius.max(r.radius);
                continue;
            }
            if n == Clip::LEVELS {
                c.rounds.rotate_left(1);
                n -= 1;
            }
            c.rounds[n] = r;
            n += 1;
        }
        c
    }
    /// Whether all of `r` can be seen.
    pub fn holds(&self, r: &Rect) -> bool {
        self.rect.contains_rect(r) && self.rounds().all(|o| o.holds(r))
    }
}

#[derive(Clone, Debug)]
pub(crate) enum PrimKind {
    Fill {
        rect: Rect,
        radii: Corners,
        paint: Paint,
    },
    Stroke {
        rect: Rect,
        radii: Corners,
        width: f32,
        paint: Paint,
    },
    Shadow {
        rect: Rect,
        radii: Corners,
        sigma: f32,
        offset: Vec2,
        color: Color,
        knockout: bool,
    },
    Arc {
        center: Point,
        radius: f32,
        width: f32,
        start: f32,
        sweep: f32,
        paint: Paint,
    },
    Line {
        a: Point,
        b: Point,
        width: f32,
        color: Color,
    },
    Mesh {
        rect: Rect,
        radii: Corners,
        paint: Paint,
        time: f32,
    },
    /// `rest` is where text or an icon would be without any transform.
    Text {
        layout: Arc<TextLayout>,
        origin: Point,
        rest: Point,
        scale: f32,
        color: Color,
    },
    Icon {
        data: IconData,
        rect: Rect,
        rest: Rect,
        color: Color,
    },
    Image {
        image: Image,
        rect: Rect,
        radii: Corners,
        uv: Rect,
    },
    Glass(Glass),
    EdgeBlur {
        rect: Rect,
        edge: Edge,
        sigma: f32,
        tint: Color,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IconData {
    pub path: PathData,
    pub view_box: f32,
    /// Stroke width in view-box units; zero fills the path instead.
    pub stroke: f32,
    /// Drawn with left and right swapped.
    pub mirrored: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PathData {
    Static(&'static str),
    Shared(Arc<str>),
}
impl From<Icon> for PathData {
    fn from(i: Icon) -> Self {
        PathData::Static(i.path)
    }
}
impl PathData {
    pub fn as_str(&self) -> &str {
        match self {
            PathData::Static(s) => s,
            PathData::Shared(s) => s,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Prim {
    pub kind: PrimKind,
    pub clip: Option<Clip>,
    pub opacity: f32,
}

impl Prim {
    const NOTHING: Prim = Prim {
        kind: PrimKind::Fill { rect: Rect::ZERO, radii: Corners::ZERO, paint: Paint::Solid(Color::TRANSPARENT) },
        clip: None,
        opacity: 0.0,
    };
    /// Whether it is a body of glass all around `part`.
    fn holds_glass(&self, part: Rect) -> bool {
        matches!(&self.kind, PrimKind::Glass(g) if g.shapes.iter().any(|s| s.rect.expand(1.0).contains_rect(&part)))
    }
}
impl PrimKind {
    /// Whether all of it can be seen within `r`.
    fn lies_in(&self, r: &Rect) -> bool {
        let free = matches!(self, PrimKind::Shadow { .. } | PrimKind::Glass(_) | PrimKind::EdgeBlur { .. });
        !free && r.contains_rect(&self.bounds())
    }
    pub fn bounds(&self) -> Rect {
        match self {
            PrimKind::Fill { rect, .. }
            | PrimKind::Stroke { rect, .. }
            | PrimKind::Shadow { rect, .. }
            | PrimKind::Mesh { rect, .. }
            | PrimKind::Icon { rect, .. }
            | PrimKind::Image { rect, .. }
            | PrimKind::EdgeBlur { rect, .. } => *rect,
            PrimKind::Glass(g) => g.bounds(),
            PrimKind::Arc { center, radius, width, .. } => {
                Rect::from_center_size(*center, Size::square((radius + width) * 2.0))
            }
            PrimKind::Line { a, b, width, .. } => Rect::from_points(*a, *b).expand(*width / 2.0),
            PrimKind::Text { layout, origin, scale, .. } => {
                rect(origin.x, origin.y, layout.size().w * scale, layout.size().h * scale)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Transform {
    scale: f32,
    offset: Vec2,
}
impl Transform {
    const IDENTITY: Transform = Transform { scale: 1.0, offset: Point::ZERO };
    fn p(&self, p: Point) -> Point {
        p * self.scale + self.offset
    }
    fn r(&self, r: Rect) -> Rect {
        rect(r.x * self.scale + self.offset.x, r.y * self.scale + self.offset.y, r.w * self.scale, r.h * self.scale)
    }
    fn c(&self, c: Corners) -> Corners {
        c.map(|r| r * self.scale)
    }
}

impl Transform {
    /// Transforms what has been drawn already.
    fn apply(&self, kind: &mut PrimKind) {
        let k = self.scale;
        match kind {
            PrimKind::Fill { rect, radii, .. }
            | PrimKind::Mesh { rect, radii, .. }
            | PrimKind::Image { rect, radii, .. } => (*rect, *radii) = (self.r(*rect), self.c(*radii)),
            PrimKind::Stroke { rect, radii, width, .. } => {
                (*rect, *radii, *width) = (self.r(*rect), self.c(*radii), *width * k);
            }
            PrimKind::Shadow { rect, radii, sigma, offset, .. } => {
                (*rect, *radii, *sigma, *offset) = (self.r(*rect), self.c(*radii), *sigma * k, *offset * k);
            }
            PrimKind::Arc { center, radius, width, .. } => {
                (*center, *radius, *width) = (self.p(*center), *radius * k, *width * k);
            }
            PrimKind::Line { a, b, width, .. } => (*a, *b, *width) = (self.p(*a), self.p(*b), *width * k),
            PrimKind::Text { origin, scale, .. } => (*origin, *scale) = (self.p(*origin), *scale * k),
            PrimKind::Icon { rect, .. } => *rect = self.r(*rect),
            PrimKind::EdgeBlur { rect, sigma, .. } => (*rect, *sigma) = (self.r(*rect), *sigma * k),
            PrimKind::Glass(g) => self.glass(g),
        }
    }
    fn glass(&self, g: &mut Glass) {
        for s in &mut g.shapes {
            s.rect = self.r(s.rect);
            s.radii = self.c(s.radii);
        }
        g.style = g.style.scaled(self.scale);
        g.merge *= self.scale;
        g.glow = g.glow.map(|(p, r, i)| (self.p(p), r * self.scale, i));
    }
}

/// Everything to draw in one frame, back to front.
#[derive(Default)]
pub struct Scene {
    pub(crate) prims: Vec<Prim>,
    pub(crate) grounds: Grounds,
    clips: Vec<Clip>,
    /// Of glass, and of everything else.
    opacities: Vec<(f32, f32)>,
    transforms: Vec<Transform>,
    /// See [`Scene::set_mirror`].
    mirror: Option<f32>,
    pub(crate) before: Option<Before>,
    /// Where something was drawn since [`Scene::start_extent`], even if it cannot be seen.
    extent: Extent,
    /// Somebody asked what can be seen, so what is drawn may depend on it.
    asked: AtomicBool,
}
/// How far drawing reaches. `None` if that depends on more than where it is.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Extent(Option<Rect>);
impl Default for Extent {
    fn default() -> Self {
        Extent(Some(Rect::ZERO))
    }
}
/// What a scene takes the place of bit by bit. See [`Scene::dissolve`].
pub(crate) struct Before {
    pub scene: Arc<Scene>,
    pub clear: Color,
    /// How much of it can still be seen.
    pub left: f32,
    /// Where the new scene spreads from.
    pub from: Option<Point>,
}
impl Before {
    /// Centre, radius and softness of the circle in which the new scene can be seen, in the
    /// pixels of a window of this size. See `dissolve.wgsl`.
    pub fn wipe(&self, w: f32, h: f32, scale: f32) -> [f32; 4] {
        let Some(from) = self.from else { return [0.0, 0.0, self.left, 0.0] };
        let c = pt(from.x * scale, from.y * scale);
        let far = [0.0, w].into_iter().flat_map(|x| [0.0, h].map(|y| c.distance(pt(x, y)))).fold(0.0, f32::max);
        // The edge begins outside of the circle, so that everything is new when it is full.
        let soft = far * 0.24;
        [c.x, c.y, (far + soft) * (1.0 - self.left) - soft, soft]
    }
}

impl Scene {
    /// An empty scene.
    pub fn new() -> Self {
        Self::default()
    }
    /// Removes everything, but keeps the memory for the next frame.
    pub fn clear(&mut self) {
        self.prims.clear();
        self.grounds.clear();
        self.clips.clear();
        self.opacities.clear();
        self.transforms.clear();
        self.mirror = None;
        self.before = None;
        self.extent = Extent::default();
    }
    /// How many things are in the scene.
    pub fn len(&self) -> usize {
        self.prims.len()
    }
    /// Whether there is nothing to draw.
    pub fn is_empty(&self) -> bool {
        self.prims.is_empty()
    }

    /// Lets this scene appear softly in place of `other`, of which the share `left` can
    /// still be seen, drawn on the colour `clear`. Pass the same `other` until it is gone.
    ///
    /// Both are blended as finished pictures, so what looks the same in both does not
    /// change in between, unlike with [`Scene::push_opacity`].
    pub fn dissolve(&mut self, other: &Arc<Scene>, clear: Color, left: f32) {
        self.before = Some(Before { scene: other.clone(), clear, left: left.clamp(0.0, 1.0), from: None });
    }
    /// Like [`Scene::dissolve`], but the new scene spreads from a point in a circle with a
    /// soft edge. Text can be read all the time, since only few words are between the two.
    pub fn spread(&mut self, other: &Arc<Scene>, clear: Color, from: Point, left: f32) {
        self.dissolve(other, clear, left);
        self.before.as_mut().into_iter().for_each(|b| b.from = Some(from));
    }
    /// Swaps left and right in everything that follows, as in an area that is this wide:
    /// what is said to be at the left edge appears at the right one. Text, images and SVG
    /// paths move but are not turned round themselves, and neither are icons, except for
    /// [directional](Icon::is_directional) ones. Returns what was set before.
    ///
    /// Widgets need not call this. It is done for them in right-to-left interfaces.
    pub fn set_mirror(&mut self, width: Option<f32>) -> Option<f32> {
        std::mem::replace(&mut self.mirror, width)
    }

    fn t(&self) -> Transform {
        self.transforms.last().copied().unwrap_or(Transform::IDENTITY)
    }
    // Mirroring comes before the transform, which is already in terms of the window.
    fn mp(&self, p: Point) -> Point {
        self.mirror.map_or(p, |w| p.mirrored(w))
    }
    fn mr(&self, r: Rect) -> Rect {
        self.mirror.map_or(r, |w| r.mirrored(w))
    }
    fn mc(&self, c: Corners) -> Corners {
        if self.mirror.is_some() { c.mirrored() } else { c }
    }
    fn paint(&self, p: Paint) -> Paint {
        match p {
            Paint::Gradient(g) if self.mirror.is_some() => Paint::Gradient(g.mirrored()),
            p => p,
        }
    }
    /// The current opacity from [`Scene::push_opacity`].
    pub fn opacity(&self) -> f32 {
        self.both_opacities().1
    }
    fn both_opacities(&self) -> (f32, f32) {
        self.opacities.last().copied().unwrap_or((1.0, 1.0))
    }
    /// Measures how far everything reaches that is drawn until [`Scene::end_extent`], which
    /// needs what this returns.
    #[doc(hidden)]
    pub fn start_extent(&mut self) -> (Extent, bool) {
        (std::mem::take(&mut self.extent), std::mem::take(self.asked.get_mut()))
    }
    #[doc(hidden)]
    pub fn end_extent(&mut self, before: (Extent, bool)) -> Option<Rect> {
        let extent = self.extent.0.filter(|_| !*self.asked.get_mut());
        *self.asked.get_mut() |= before.1;
        self.extent = before.0;
        self.reach(extent);
        extent
    }
    /// Counts `r`, in window coordinates, as drawn.
    #[doc(hidden)]
    pub fn reach(&mut self, r: Option<Rect>) {
        self.extent.0 = self.extent.0.and_then(|e| r.map(|r| e.union(&r)));
    }
    /// Where `r` is in the window, unless it is being scaled.
    #[doc(hidden)]
    pub fn in_window(&self, r: Rect) -> Option<Rect> {
        let t = self.t();
        (t.scale == 1.0).then(|| t.r(self.mr(r)))
    }
    /// Where `r` is in the window.
    pub(crate) fn place(&self, r: Rect) -> Rect {
        self.t().r(self.mr(r))
    }
    /// Whether nothing of `r`, in window coordinates, can be seen.
    #[doc(hidden)]
    pub fn hides(&self, r: &Rect) -> bool {
        self.clips.last().is_some_and(|c| c.rect.is_empty() || !c.rect.intersects(r))
    }
    fn push(&mut self, bounds: Rect, kind: PrimKind) {
        self.reach(Some(bounds));
        let (of_glass, opacity) = self.both_opacities();
        let opacity = if matches!(kind, PrimKind::Glass(_)) { of_glass } else { opacity };
        let Rect { x, y, w, h } = bounds;
        // What an app has calculated may have come from a division by zero.
        if opacity <= 0.001 || ![x, y, w, h].iter().all(|v| v.is_finite()) {
            return;
        }
        if self.hides(&bounds) {
            return;
        }
        let clip = self.clips.last().copied();
        self.grounds.add(self.prims.len(), &kind, bounds);
        self.prims.push(Prim { kind, clip, opacity });
    }

    /// Limits drawing to a rounded rectangle until the matching [`Scene::pop_clip`].
    /// Nested clips intersect. Each keeps its rounding, up to three whose corners can be seen
    /// at the same place.
    pub fn push_clip(&mut self, r: Rect, radius: f32) {
        let t = self.t();
        let new = Round { rect: t.r(self.mr(r)), radius: radius * t.scale };
        let all = Clip::new(new.rect);
        self.clips.push(self.clips.last().unwrap_or(&all).within(new));
    }
    /// Ends the innermost [`push_clip`](Scene::push_clip).
    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }
    /// The visible area in window coordinates, if clipped.
    pub fn clip_bounds(&self) -> Option<Rect> {
        self.asked.store(true, Ordering::Relaxed);
        self.clips.last().map(|c| self.mr(c.rect))
    }
    /// Multiplies the opacity of everything drawn until [`Scene::pop_opacity`].
    pub fn push_opacity(&mut self, o: f32) {
        let ((glass, rest), o) = (self.both_opacities(), o.clamp(0.0, 1.0));
        self.opacities.push((glass * o, rest * o));
    }
    /// Like [`push_opacity`](Self::push_opacity), for glass that appears or goes away with
    /// something on it. That is seen only while the glass hides what is behind it, so text
    /// never lies on top of other text.
    pub fn push_appearance(&mut self, o: f32) {
        let ((glass, rest), o) = (self.both_opacities(), o.clamp(0.0, 1.0));
        self.opacities.push((glass * o, rest * ((o - 0.3) / 0.7).max(0.0)));
    }
    /// Ends the innermost [`push_opacity`](Scene::push_opacity) or
    /// [`push_appearance`](Scene::push_appearance).
    pub fn pop_opacity(&mut self) {
        self.opacities.pop();
    }
    /// Scales around `anchor`, then moves by `offset`, until [`Scene::pop_transform`].
    pub fn push_transform(&mut self, scale: f32, anchor: Point, offset: Vec2) {
        let t = self.t();
        let (anchor, offset) = match self.mirror {
            Some(w) => (anchor.mirrored(w), offset.mirrored(0.0)),
            None => (anchor, offset),
        };
        let local = anchor * (1.0 - scale) + offset;
        self.transforms.push(Transform { scale: t.scale * scale, offset: t.p(local) });
    }
    /// Ends the innermost [`push_transform`](Scene::push_transform).
    pub fn pop_transform(&mut self) {
        self.transforms.pop();
    }

    /// Draws a filled shape. Colours and gradients both work as `paint`.
    pub fn fill(&mut self, r: Rect, radii: impl Into<Corners>, paint: impl Into<Paint>) {
        let t = self.t();
        let (r, paint) = (t.r(self.mr(r)), self.paint(paint.into()));
        if r.is_empty() || matches!(&paint, Paint::Solid(c) if c.a <= 0.0) {
            return;
        }
        self.push(r, PrimKind::Fill { rect: r, radii: t.c(self.mc(radii.into())), paint });
    }
    /// Draws a border of `width` just inside the edge of `r`.
    pub fn stroke(&mut self, r: Rect, radii: impl Into<Corners>, width: f32, paint: impl Into<Paint>) {
        let t = self.t();
        let (r, paint) = (t.r(self.mr(r)), self.paint(paint.into()));
        if r.is_empty() || width <= 0.0 || matches!(&paint, Paint::Solid(c) if c.a <= 0.0) {
            return;
        }
        self.push(r, PrimKind::Stroke { rect: r, radii: t.c(self.mc(radii.into())), width: width * t.scale, paint });
    }
    /// Draws a soft shadow. With `knockout` nothing is drawn beneath the shape itself,
    /// which is what translucent surfaces need.
    pub fn shadow(
        &mut self,
        r: Rect,
        radii: impl Into<Corners>,
        blur: f32,
        offset: Vec2,
        color: Color,
        knockout: bool,
    ) {
        let t = self.t();
        let r = t.r(self.mr(r));
        if color.a <= 0.0 || r.is_empty() {
            return;
        }
        let (sigma, offset) = ((blur * t.scale).max(0.3), offset * t.scale);
        let b = r.translate(offset).expand(sigma * 3.0);
        self.push(b, PrimKind::Shadow { rect: r, radii: t.c(self.mc(radii.into())), sigma, offset, color, knockout });
    }
    /// Draws a round-capped arc. Angles are radians, clockwise, with 0 pointing right.
    pub fn arc(&mut self, center: Point, radius: f32, width: f32, start: f32, sweep: f32, paint: impl Into<Paint>) {
        let t = self.t();
        let start = if self.mirror.is_some() { std::f32::consts::PI - start - sweep } else { start };
        let (center, radius, width) = (t.p(self.mp(center)), radius * t.scale, width * t.scale);
        let b = Rect::from_center_size(center, Size::square((radius + width) * 2.0));
        self.push(b, PrimKind::Arc { center, radius, width, start, sweep, paint: self.paint(paint.into()) });
    }
    /// Draws a round-capped line.
    pub fn line(&mut self, a: Point, b: Point, width: f32, color: Color) {
        let t = self.t();
        let (a, b, width) = (t.p(self.mp(a)), t.p(self.mp(b)), width * t.scale);
        self.push(Rect::from_points(a, b).expand(width), PrimKind::Line { a, b, width, color });
    }
    /// Draws a soft, slowly flowing blend of up to eight colours. `time` is in seconds.
    pub fn mesh_gradient(&mut self, r: Rect, radii: impl Into<Corners>, colors: &[Color], time: f32) {
        let t = self.t();
        let r = t.r(self.mr(r));
        let paint = Gradient::horizontal(colors).into();
        self.push(r, PrimKind::Mesh { rect: r, radii: t.c(self.mc(radii.into())), paint, time });
    }
    /// Draws a laid-out text with its top left corner at `origin`. `color` applies to
    /// all spans that do not have a colour of their own.
    pub fn text(&mut self, layout: &Arc<TextLayout>, origin: Point, color: Color) {
        let t = self.t();
        let s = layout.size();
        let rest = self.mr(Rect::from_origin_size(origin, s)).origin();
        let origin = t.p(rest);
        let b = rect(origin.x, origin.y, s.w * t.scale, s.h * t.scale).expand(8.0 * t.scale);
        self.push(b, PrimKind::Text { layout: layout.clone(), origin, rest, scale: t.scale, color });
    }
    /// Draws an icon centred in `r`. `weight` is the stroke width on the icon's
    /// 24-unit grid, where 2.0 is regular.
    pub fn icon(&mut self, icon: Icon, r: Rect, weight: f32, color: Color) {
        self.path(icon.into(), icon.view_box as f32, r, weight, color, icon.is_directional());
    }
    /// Draws an icon with its outline filled in.
    pub fn icon_filled(&mut self, icon: Icon, r: Rect, weight: f32, color: Color) {
        self.path(icon.into(), icon.view_box as f32, r, 0.0, color, icon.is_directional());
        self.path(icon.into(), icon.view_box as f32, r, weight, color, icon.is_directional());
    }
    /// Draws SVG path data scaled from a square `view_box` into `r`. A `stroke` of zero
    /// fills the path. The result is cached, so avoid changing the data every frame.
    pub fn svg_path(&mut self, data: &Arc<str>, view_box: f32, r: Rect, stroke: f32, color: Color) {
        self.path(PathData::Shared(data.clone()), view_box, r, stroke, color, false);
    }
    fn path(&mut self, path: PathData, view_box: f32, r: Rect, stroke: f32, color: Color, directional: bool) {
        let side = r.w.min(r.h);
        let rest = self.mr(Rect::from_center_size(r.center(), Size::square(side)));
        let r = self.t().r(rest);
        if color.a > 0.0 && !r.is_empty() && view_box > 0.0 && stroke.is_finite() {
            let mirrored = directional && self.mirror.is_some();
            let data = IconData { path, view_box, stroke, mirrored };
            self.push(r.expand(2.0), PrimKind::Icon { data, rect: r, rest, color });
        }
    }
    /// Draws a picture into `r`.
    pub fn image(&mut self, image: &Image, r: Rect, radii: impl Into<Corners>, mode: ContentMode) {
        let t = self.t();
        let mut r = t.r(self.mr(r));
        if r.is_empty() {
            return;
        }
        let s = image.size();
        let (kx, ky) = (r.w / s.w, r.h / s.h);
        let mut uv = rect(0.0, 0.0, 1.0, 1.0);
        match mode {
            ContentMode::Stretch => {}
            ContentMode::Fill => {
                let k = kx.max(ky);
                uv = Rect::from_center_size(pt(0.5, 0.5), Size::new(kx / k, ky / k));
            }
            ContentMode::Fit => {
                let k = kx.min(ky);
                r = Rect::from_center_size(r.center(), Size::new(s.w * k, s.h * k));
            }
        }
        self.push(r, PrimKind::Image { image: image.clone(), rect: r, radii: t.c(self.mc(radii.into())), uv });
    }
    /// Draws glass over everything added so far.
    pub fn glass(&mut self, mut g: Glass) {
        let t = self.t();
        if self.mirror.is_some() {
            for s in &mut g.shapes {
                (s.rect, s.radii) = (self.mr(s.rect), s.radii.mirrored());
            }
            g.glow = g.glow.map(|(p, r, i)| (self.mp(p), r, i));
        }
        if t != Transform::IDENTITY {
            t.glass(&mut g);
        }
        g.shapes.retain(|s| !s.rect.is_empty());
        if g.shapes.is_empty() || g.opacity <= 0.001 {
            return;
        }
        let b = g.bounds().expand(g.style.shadow_blur * 3.0 + g.style.shadow_y.abs());
        self.push(b, PrimKind::Glass(g));
    }
    /// Blurs what is behind `r`, strongest at `edge` and fading to nothing on the
    /// opposite side. `tint` fades in the same way.
    pub fn edge_blur(&mut self, r: Rect, edge: Edge, blur: f32, tint: Color) {
        let t = self.t();
        let r = t.r(self.mr(r));
        let edge = if self.mirror.is_some() { edge.mirrored() } else { edge };
        if !r.is_empty() {
            self.push(r, PrimKind::EdgeBlur { rect: r, edge, sigma: blur * t.scale, tint });
        }
    }
    /// Splits it into the glass that it starts with, if any, and what lies on that.
    pub fn take_glass(&mut self) -> Option<(Glass, Scene)> {
        let Prim { kind: PrimKind::Glass(g), opacity, .. } = self.prims.first()? else { return None };
        let glass = Glass { opacity: g.opacity * opacity, ..g.clone() };
        self.grounds.clear();
        Some((glass, Scene { prims: self.prims.drain(..).skip(1).collect(), ..Scene::default() }))
    }
    /// Takes out a body of glass and what is on it, to draw them elsewhere with
    /// [`glass`](Scene::glass) and [`picture`](Scene::picture). It is the glass that `items`,
    /// counted by [`len`](Scene::len), start with, or else the one that they lie on at `part`,
    /// without its neighbours. Does nothing if some of it is hidden, or if it could not flow
    /// into `other` because that has another colour or covers it.
    pub fn lift(&mut self, items: std::ops::Range<usize>, part: Rect, other: &Glass) -> Option<(Glass, Scene)> {
        let own = matches!(self.prims.get(items.start)?.kind, PrimKind::Glass(_));
        let at = if own { items.start } else { self.prims[..items.start].iter().rposition(|p| p.holds_glass(part))? };
        let Prim { kind: PrimKind::Glass(g), clip, opacity } = &self.prims[at] else { return None };
        let i = g.shapes.iter().position(|s| own || s.rect.expand(1.0).contains_rect(&part))?;
        let body = g.shapes[i];
        let near = |s: &GlassShape| s.rect.expand(g.merge).intersects(&body.rect);
        if clip.is_some_and(|c| !c.holds(&body.rect))
            || other.bounds().intersects(&body.rect)
            || !g.style.tint.resembles(other.style.tint)
            || g.shapes.iter().enumerate().any(|(n, s)| n != i && near(s))
        {
            return None;
        }
        let taken: Vec<usize> = if own && g.shapes.len() == 1 {
            (at + 1..items.end).collect()
        } else {
            let on = |k: &usize| self.prims[*k].kind.lies_in(&body.rect.expand(1.0));
            (at + 1..self.prims.len()).filter(on).collect()
        };
        let glass = Glass { shapes: vec![body], opacity: g.opacity * opacity, ..g.clone() };
        // What is left keeps its number.
        let rest = taken.into_iter().map(|k| std::mem::replace(&mut self.prims[k], Prim::NOTHING)).collect();
        match &mut self.prims[at].kind {
            PrimKind::Glass(g) if g.shapes.len() > 1 => drop(g.shapes.remove(i)),
            _ => self.prims[at] = Prim::NOTHING,
        }
        Some((glass, Scene { prims: rest, ..Scene::default() }))
    }
    /// A copy of `items`, counted by [`len`](Scene::len), as they are in the window.
    pub fn part(&self, items: std::ops::Range<usize>) -> Scene {
        Scene { prims: self.prims[items].to_vec(), ..Scene::default() }
    }
    /// Takes out `items`, counted by [`len`](Scene::len), each as a scene of its own, to draw
    /// them elsewhere with [`picture`](Scene::picture).
    pub fn take(&mut self, items: std::ops::Range<usize>) -> Vec<Scene> {
        // What is left keeps its number.
        let taken = self.prims[items].iter_mut().map(|p| std::mem::replace(p, Prim::NOTHING));
        let alone = |p| Scene { prims: vec![p], ..Scene::default() };
        taken.filter(|p| p.opacity > 0.0).map(alone).collect()
    }
    /// Adds what is in `other` exactly as it is there.
    pub fn append(&mut self, mut other: Scene) {
        for (i, p) in other.prims.iter().enumerate() {
            self.grounds.add(self.prims.len() + i, &p.kind, p.kind.bounds());
        }
        self.prims.append(&mut other.prims);
    }
    /// Whether both start with the same text or icon in the same colour, wherever it is.
    pub fn starts_like(&self, other: &Scene) -> bool {
        let (Some(a), Some(b)) = (self.prims.first(), other.prims.first()) else { return false };
        a.opacity == b.opacity
            && match (&a.kind, &b.kind) {
                (PrimKind::Text { layout: a, color: x, .. }, PrimKind::Text { layout: b, color: y, .. }) => {
                    x == y && a.looks_like(b)
                }
                (PrimKind::Icon { data: a, color: x, .. }, PrimKind::Icon { data: b, color: y, .. }) => {
                    a == b && x == y
                }
                _ => false,
            }
    }
    /// The smallest rectangle around everything in it.
    pub fn bounds(&self) -> Rect {
        let all = self.prims.iter().map(|p| p.kind.bounds());
        all.reduce(|a, b| a.union(&b)).unwrap_or(Rect::ZERO)
    }
    /// Draws everything in `other` as one picture, scaled around `anchor` and then moved by
    /// `offset`, all in window coordinates. For what has to be seen in a place, or for longer,
    /// than the views it was made from.
    pub fn picture(&mut self, other: &Scene, scale: f32, anchor: Point, offset: Vec2) {
        self.reach(None);
        let t = Transform { scale, offset: anchor * (1.0 - scale) + offset };
        for p in &other.prims {
            let mut p = p.clone();
            t.apply(&mut p.kind);
            if let Some(c) = &mut p.clip {
                c.rect = t.r(c.rect);
                for r in c.rounds.iter_mut().filter(|r| r.radius > 0.0) {
                    *r = Round { rect: t.r(r.rect), radius: r.radius * scale };
                }
            }
            if let Some(outer) = self.clips.last() {
                let inner = p.clip.unwrap_or_else(|| Clip::new(outer.rect));
                let all = outer.rounds().chain(inner.rounds()).fold(Clip::new(outer.rect), |c, r| c.within(*r));
                p.clip = Some(all.within(Round { rect: inner.rect, radius: 0.0 }));
            }
            let (glass, rest) = self.both_opacities();
            p.opacity *= if matches!(p.kind, PrimKind::Glass(_)) { glass } else { rest };
            if p.opacity > 0.001 {
                self.grounds.add(self.prims.len(), &p.kind, p.kind.bounds());
                self.prims.push(p);
            }
        }
    }
}

/// One item of a [`Scene`] as it appears on screen, for tests that follow motion from
/// frame to frame.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub kind: &'static str,
    /// The same for the same icon, or text of the same size, in another frame.
    pub id: u64,
    pub rect: Rect,
    pub radius: f32,
    /// How visible it is, from its colour and the opacity around it.
    pub alpha: f32,
    pub color: Color,
    pub clip: Option<Rect>,
}
impl Scene {
    /// The same without text and icons from the first body of glass on, and how many things
    /// there are beneath that. For tests that measure whether they can be read.
    #[doc(hidden)]
    pub fn without_ink(&self) -> (Scene, usize) {
        let beneath = self.prims.iter().position(|p| matches!(p.kind, PrimKind::Glass(_))).unwrap_or(self.prims.len());
        let ink = |p: &Prim| matches!(p.kind, PrimKind::Text { .. } | PrimKind::Icon { .. });
        let bare = self.prims.iter().enumerate().filter(|(i, p)| *i < beneath || !ink(p));
        (Scene { prims: bare.map(|(_, p)| p.clone()).collect(), ..Scene::default() }, beneath)
    }
    /// Everything that will be drawn, back to front.
    #[doc(hidden)]
    pub fn drawn(&self) -> Vec<Drawn> {
        let solid = |p: &Paint| match p {
            Paint::Solid(c) => *c,
            Paint::Gradient(g) => g.stops.first().map_or(Color::TRANSPARENT, |s| s.1),
        };
        let one = |p: &Prim| {
            let (kind, id, rect, radius, color) = match &p.kind {
                PrimKind::Fill { rect, radii, paint } => ("fill", 0, *rect, radii.tl, solid(paint)),
                PrimKind::Stroke { rect, radii, paint, .. } => ("stroke", 0, *rect, radii.tl, solid(paint)),
                PrimKind::Shadow { rect, radii, color, .. } => ("shadow", 0, *rect, radii.tl, *color),
                PrimKind::Arc { center, radius, sweep, paint, .. } => {
                    ("arc", 0, Rect::from_center_size(*center, Size::square(radius * 2.0)), *sweep, solid(paint))
                }
                PrimKind::Line { a, b, color, .. } => ("line", 0, Rect::from_points(*a, *b), 0.0, *color),
                PrimKind::Mesh { rect, radii, paint, .. } => ("mesh", 0, *rect, radii.tl, solid(paint)),
                PrimKind::Text { layout, origin, scale, color, .. } => {
                    let s = layout.size();
                    let r = rect(origin.x, origin.y, s.w * scale, s.h * scale);
                    ("text", (s.w.to_bits() as u64) << 32 | s.h.to_bits() as u64, r, 0.0, *color)
                }
                PrimKind::Icon { data, rect, color, .. } => {
                    ("icon", data.path.as_str().as_ptr() as usize as u64, *rect, 0.0, *color)
                }
                PrimKind::Image { image, rect, radii, .. } => ("image", image.0.id, *rect, radii.tl, Color::BLACK),
                PrimKind::Glass(g) => ("glass", 0, g.bounds(), g.shapes[0].radii.tl, Color::BLACK.fade(g.opacity)),
                PrimKind::EdgeBlur { rect, tint, .. } => ("blur", 0, *rect, 0.0, *tint),
            };
            Drawn { kind, id, rect, radius, alpha: color.a * p.opacity, color, clip: p.clip.map(|c| c.rect) }
        };
        let mut all = Vec::with_capacity(self.prims.len());
        for p in &self.prims {
            let d = one(p);
            match &p.kind {
                // Drops flow together and part without a visible change.
                PrimKind::Glass(g) => {
                    all.extend(g.shapes.iter().map(|s| Drawn { rect: s.rect, radius: s.radii.tl, ..d.clone() }))
                }
                _ => all.push(d),
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_can_be_a_file_for_the_system() {
        let icon = Icon { name: "arrow", path: "M20 12H4l4-4", view_box: 24 };
        let read = |turned| image::load_from_memory(&icon.png(32, turned).unwrap()).unwrap().into_rgba8();
        let (plain, turned) = (read(false), read(true));
        assert_eq!((plain.dimensions(), plain.get_pixel(0, 0).0[3]), ((32, 32), 0));
        // The line is in the middle, and the head on one side.
        assert_eq!(plain.get_pixel(16, 16).0, [0, 0, 0, 255]);
        assert!(plain.get_pixel(9, 12).0[3] > 100 && plain.get_pixel(22, 12).0[3] == 0);
        let there = image::imageops::flip_horizontal(&plain);
        let same = there.pixels().zip(turned.pixels()).all(|(a, b)| a.0[3].abs_diff(b.0[3]) < 4);
        assert!(same, "the other one is its mirror image");
    }

    #[test]
    fn a_picture_is_the_same_as_drawing_transformed() {
        let draw = |s: &mut Scene| {
            s.push_clip(rect(10.0, 10.0, 60.0, 40.0), 9.0);
            s.fill(rect(12.0, 8.0, 40.0, 30.0), 6.0, Color::BLACK);
            s.stroke(rect(12.0, 8.0, 40.0, 30.0), 6.0, 2.0, Color::BLACK);
            s.shadow(rect(12.0, 8.0, 40.0, 30.0), 6.0, 5.0, pt(1.0, 2.0), Color::BLACK, true);
            s.arc(pt(30.0, 30.0), 8.0, 2.0, 0.0, 2.0, Color::BLACK);
            s.line(pt(12.0, 12.0), pt(40.0, 30.0), 1.5, Color::BLACK);
            s.pop_clip();
            s.glass(Glass::new(rect(0.0, 0.0, 50.0, 50.0), 12.0, GlassStyle::LIGHT));
            s.edge_blur(rect(0.0, 0.0, 50.0, 10.0), Edge::Top, 3.0, Color::WHITE);
        };
        let (mut plain, mut picture, mut direct) = (Scene::new(), Scene::new(), Scene::new());
        draw(&mut plain);
        picture.push_opacity(0.5);
        picture.picture(&plain, 1.5, pt(20.0, 10.0), pt(100.0, 7.0));
        direct.push_opacity(0.5);
        direct.push_transform(1.5, pt(20.0, 10.0), pt(100.0, 7.0));
        draw(&mut direct);
        let all = |s: &Scene| s.prims.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>();
        assert_eq!((picture.len(), all(&picture)), (7, all(&direct)));
    }

    #[test]
    fn parts_can_be_taken_out_and_put_back() {
        let mut s = Scene::new();
        s.fill(rect(0.0, 0.0, 50.0, 50.0), 0.0, Color::BLACK);
        s.push_opacity(0.5);
        let plus = Icon { name: "plus", path: "M5 12h14M12 5v14", view_box: 24 };
        let icon = |s: &mut Scene, x: f32, c| s.icon(plus, rect(x, 0.0, 20.0, 20.0), 2.0, c);
        icon(&mut s, 0.0, Color::BLACK);
        icon(&mut s, 30.0, Color::BLACK);
        icon(&mut s, 30.0, Color::WHITE);
        let before = s.drawn();
        let mut parts = s.take(1..4);
        assert_eq!((s.len(), parts.len()), (4, 3));
        assert!(s.drawn()[1..].iter().all(|d| d.alpha == 0.0));
        assert!(parts[0].starts_like(&parts[1]) && !parts[1].starts_like(&parts[2]));
        assert_eq!(parts[1].bounds(), rect(30.0, 0.0, 20.0, 20.0));
        parts.drain(..).for_each(|p| s.append(p));
        assert_eq!(s.drawn()[4..], before[1..]);
    }

    #[test]
    fn a_picture_stays_within_the_clip_around_it() {
        let mut inner = Scene::new();
        inner.fill(rect(0.0, 0.0, 50.0, 50.0), 0.0, Color::BLACK);
        inner.push_clip(rect(10.0, 10.0, 60.0, 60.0), 0.0);
        inner.fill(rect(0.0, 0.0, 50.0, 50.0), 0.0, Color::BLACK);
        let mut s = Scene::new();
        s.push_clip(rect(0.0, 0.0, 40.0, 40.0), 8.0);
        s.picture(&inner, 1.0, Point::ZERO, Point::ZERO);
        let clips: Vec<_> = s.prims.iter().map(|p| p.clip.unwrap().rect).collect();
        assert_eq!(clips, [rect(0.0, 0.0, 40.0, 40.0), rect(10.0, 10.0, 30.0, 30.0)]);
        assert_eq!(s.prims[0].clip.unwrap().rounds().next().unwrap().radius, 8.0);
    }

    #[test]
    fn glass_is_lifted_with_what_is_on_it() {
        let (r, next) = (rect(0.0, 0.0, 40.0, 40.0), rect(60.0, 0.0, 90.0, 40.0));
        let on = rect(100.0, 5.0, 30.0, 30.0);
        let far = Glass::new(rect(500.0, 0.0, 9.0, 9.0), 0.0, GlassStyle::LIGHT);
        let draw = || {
            let mut s = Scene::new();
            let shape = |rect| GlassShape { rect, radii: Corners::all(9.0) };
            s.fill(rect(0.0, 0.0, 200.0, 200.0), 0.0, Color::BLACK);
            s.glass(Glass::merged(vec![shape(r), shape(next)], 10.0, GlassStyle::LIGHT));
            s.fill(rect(65.0, 5.0, 30.0, 30.0), 2.0, Color::WHITE);
            s.fill(on, 3.0, Color::WHITE);
            s.fill(r, 4.0, Color::WHITE);
            s
        };
        // Of two bodies only the one that the item lies on, and all that is on that.
        let mut s = draw();
        let (glass, rest) = s.lift(3..4, on, &far).unwrap();
        assert_eq!((glass.shapes[0].rect, glass.shapes.len()), (next, 1));
        assert_eq!(rest.drawn().iter().map(|d| d.radius).collect::<Vec<_>>(), [2.0, 3.0]);
        let left: Vec<_> = s.drawn().iter().map(|d| (d.rect.w, d.alpha)).collect();
        assert_eq!(left, [(200.0, 1.0), (40.0, 1.0), (0.0, 0.0), (0.0, 0.0), (40.0, 1.0)]);
        let red = Glass { style: GlassStyle::LIGHT.tinted(Color::rgb(1.0, 0.0, 0.0), 0.9), ..far.clone() };
        assert!(draw().lift(3..4, on, &red).is_none(), "it would change its colour");
        assert!(draw().lift(3..4, on, &Glass::new(on, 0.0, GlassStyle::LIGHT)).is_none(), "it is covered");
        assert!(draw().lift(0..1, on, &far).is_none(), "there is no glass beneath");
        s.push_clip(rect(0.0, 0.0, 20.0, 40.0), 0.0);
        s.glass(Glass::new(r, 9.0, GlassStyle::LIGHT));
        assert!(s.lift(5..6, r, &far).is_none(), "a part of it is hidden");
    }

    #[test]
    fn an_area_that_fills_a_rounded_clip_keeps_its_corners() {
        let mut s = Scene::new();
        let r = rect(0.0, 0.0, 100.0, 80.0);
        let rounds = |s: &Scene| s.clips.last().unwrap().rounds().map(|r| r.radius).collect::<Vec<_>>();
        s.push_clip(r, 14.0);
        s.push_clip(r, 0.0);
        assert_eq!(rounds(&s), [14.0]);
        s.push_clip(r, 20.0);
        assert_eq!(rounds(&s), [20.0], "there is only one edge");
        s.push_clip(rect(20.0, 20.0, 10.0, 10.0), 0.0);
        assert!(rounds(&s).is_empty(), "nowhere near the corners");
    }

    #[test]
    fn nested_clips_keep_all_corners_that_matter() {
        let mut s = Scene::new();
        s.push_clip(rect(0.0, 0.0, 100.0, 100.0), 20.0);
        s.push_clip(rect(0.0, 50.0, 60.0, 100.0), 30.0);
        let c = *s.clips.last().unwrap();
        assert_eq!(c.rect, rect(0.0, 50.0, 60.0, 50.0));
        assert_eq!(c.rounds().map(|r| (r.rect.h, r.radius)).collect::<Vec<_>>(), [(100.0, 20.0), (100.0, 30.0)]);
        for i in 0..4 {
            s.push_clip(rect(0.0, 50.0 + i as f32, 60.0, 100.0), 25.0);
        }
        assert_eq!(s.clips.last().unwrap().rounds().count(), Clip::LEVELS);
    }

    #[test]
    fn transforms_compose_from_the_outside_in() {
        let mut s = Scene::new();
        s.push_transform(2.0, pt(10.0, 10.0), Point::ZERO);
        s.push_transform(0.5, pt(10.0, 10.0), pt(4.0, 0.0));
        s.fill(rect(10.0, 10.0, 10.0, 10.0), 0.0, Color::BLACK);
        let PrimKind::Fill { rect: r, .. } = &s.prims[0].kind else { panic!() };
        assert_eq!(*r, rect(18.0, 10.0, 10.0, 10.0));
    }

    #[test]
    fn a_mirrored_scene_swaps_left_and_right_but_not_text_and_pictures() {
        let mut s = Scene::new();
        assert_eq!(s.set_mirror(Some(100.0)), None);
        let r = rect(10.0, 0.0, 20.0, 10.0);
        s.fill(r, Corners::new(1.0, 2.0, 3.0, 4.0), Gradient::horizontal(&[Color::BLACK, Color::WHITE]));
        let PrimKind::Fill { rect: at, radii, paint: Paint::Gradient(g) } = &s.prims[0].kind else { panic!() };
        assert_eq!((*at, *radii), (rect(70.0, 0.0, 20.0, 10.0), Corners::new(2.0, 1.0, 4.0, 3.0)));
        assert_eq!(g.kind, GradientKind::Linear { start: pt(1.0, 0.0), end: pt(0.0, 0.0) });

        // Transforms and clips are given in the same mirrored terms.
        s.push_transform(2.0, pt(10.0, 0.0), pt(5.0, 0.0));
        s.fill(r, 0.0, Color::BLACK);
        let PrimKind::Fill { rect: at, .. } = &s.prims[1].kind else { panic!() };
        assert_eq!(*at, rect(45.0, 0.0, 40.0, 20.0));
        s.pop_transform();
        s.push_clip(r, 0.0);
        assert_eq!(s.clip_bounds(), Some(r));

        let square = Rect::from_center_size(r.center(), Size::square(10.0));
        let icon = |name| Icon { name, path: "M0 0h9", view_box: 24 };
        for (name, turned) in [("chevron-left", true), ("check", false)] {
            s.icon(icon(name), r, 2.0, Color::BLACK);
            let PrimKind::Icon { data, rect: at, .. } = &s.prims.last().unwrap().kind else { panic!() };
            assert_eq!((data.mirrored, *at), (turned, square.mirrored(100.0)));
        }
        s.set_mirror(None);
        s.icon(icon("chevron-left"), Rect::from_center_size(pt(80.0, 5.0), Size::square(10.0)), 2.0, Color::BLACK);
        let PrimKind::Icon { data, .. } = &s.prims.last().unwrap().kind else { panic!() };
        assert!(!data.mirrored);
    }

    #[test]
    fn directional_icons_can_be_looked_up() {
        assert!(DIRECTIONAL.is_sorted());
    }

    #[test]
    fn clipped_and_invisible_items_are_dropped() {
        let mut s = Scene::new();
        s.push_clip(rect(0.0, 0.0, 10.0, 10.0), 0.0);
        s.fill(rect(20.0, 0.0, 5.0, 5.0), 0.0, Color::BLACK);
        s.push_opacity(0.0);
        s.fill(rect(0.0, 0.0, 5.0, 5.0), 0.0, Color::BLACK);
        assert!(s.is_empty());
    }
}
