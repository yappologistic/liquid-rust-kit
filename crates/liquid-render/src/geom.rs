//! Plain geometry types. All UI coordinates are logical pixels with y pointing down.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// A position or a displacement.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Alias used where a displacement is meant instead of a position.
pub type Vec2 = Point;

/// Shorthand for [`Point::new`].
pub const fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Point {
    /// The top left corner of the window.
    pub const ZERO: Point = pt(0.0, 0.0);
    /// A point from its coordinates. [`pt`] is shorter.
    pub const fn new(x: f32, y: f32) -> Self {
        pt(x, y)
    }
    /// The distance from zero.
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }
    /// The distance between two points.
    pub fn distance(self, o: Point) -> f32 {
        (self - o).length()
    }
    /// The point on the way to `o`, at `t` from 0 to 1.
    pub fn lerp(self, o: Point, t: f32) -> Point {
        self + (o - self) * t
    }
    /// The mirror image in an area that is `width` wide and starts at 0.
    pub fn mirrored(self, width: f32) -> Point {
        pt(width - self.x, self.y)
    }
}
impl Add for Point {
    type Output = Point;
    fn add(self, o: Point) -> Point {
        pt(self.x + o.x, self.y + o.y)
    }
}
impl Sub for Point {
    type Output = Point;
    fn sub(self, o: Point) -> Point {
        pt(self.x - o.x, self.y - o.y)
    }
}
impl AddAssign for Point {
    fn add_assign(&mut self, o: Point) {
        *self = *self + o
    }
}
impl SubAssign for Point {
    fn sub_assign(&mut self, o: Point) {
        *self = *self - o
    }
}
impl Mul<f32> for Point {
    type Output = Point;
    fn mul(self, k: f32) -> Point {
        pt(self.x * k, self.y * k)
    }
}
impl Div<f32> for Point {
    type Output = Point;
    fn div(self, k: f32) -> Point {
        pt(self.x / k, self.y / k)
    }
}
impl Neg for Point {
    type Output = Point;
    fn neg(self) -> Point {
        pt(-self.x, -self.y)
    }
}

/// A width and a height in logical pixels.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

/// Shorthand for [`Size::new`].
pub const fn size(w: f32, h: f32) -> Size {
    Size { w, h }
}

impl Size {
    /// No size at all.
    pub const ZERO: Size = size(0.0, 0.0);
    /// A size from width and height. [`size`] is shorter.
    pub const fn new(w: f32, h: f32) -> Self {
        size(w, h)
    }
    /// The same width and height.
    pub const fn square(s: f32) -> Self {
        size(s, s)
    }
    /// The larger width and the larger height of both.
    pub fn max(self, o: Size) -> Size {
        size(self.w.max(o.w), self.h.max(o.h))
    }
    /// The smaller width and the smaller height of both.
    pub fn min(self, o: Size) -> Size {
        size(self.w.min(o.w), self.h.min(o.h))
    }
}

/// An axis-aligned rectangle.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Shorthand for [`Rect::new`].
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    /// An empty rectangle at the origin.
    pub const ZERO: Rect = rect(0.0, 0.0, 0.0, 0.0);
    /// A rectangle from its top left corner and its size. [`rect`] is shorter.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        rect(x, y, w, h)
    }
    /// A rectangle from its top left corner and its size.
    pub fn from_origin_size(o: Point, s: Size) -> Self {
        rect(o.x, o.y, s.w, s.h)
    }
    /// A rectangle around a point.
    pub fn from_center_size(c: Point, s: Size) -> Self {
        rect(c.x - s.w / 2.0, c.y - s.h / 2.0, s.w, s.h)
    }
    /// The rectangle between two opposite corners, in any order.
    pub fn from_points(a: Point, b: Point) -> Self {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        rect(x0, y0, x1 - x0, y1 - y0)
    }
    /// The right edge.
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    /// The bottom edge.
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    /// The top left corner.
    pub fn origin(&self) -> Point {
        pt(self.x, self.y)
    }
    /// Its width and height.
    pub fn size(&self) -> Size {
        size(self.w, self.h)
    }
    /// The point in the middle.
    pub fn center(&self) -> Point {
        pt(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    /// Whether it has no area.
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
    /// Whether the point is inside. The right and bottom edges do not belong to it.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.right() && p.y < self.bottom()
    }
    /// Whether all of `o` is inside.
    pub fn contains_rect(&self, o: &Rect) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }
    /// Whether both have some area in common.
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    /// What both have in common, which can be empty.
    pub fn intersect(&self, o: &Rect) -> Rect {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = self.right().min(o.right());
        let y1 = self.bottom().min(o.bottom());
        rect(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }
    /// The smallest rectangle around both.
    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let x0 = self.x.min(o.x);
        let y0 = self.y.min(o.y);
        rect(x0, y0, self.right().max(o.right()) - x0, self.bottom().max(o.bottom()) - y0)
    }
    /// Grows every side by `d` (shrinks when negative, never below zero size).
    pub fn expand(&self, d: f32) -> Rect {
        self.expand_xy(d, d)
    }
    /// Like [`expand`](Rect::expand), by different amounts sideways and up and down.
    pub fn expand_xy(&self, dx: f32, dy: f32) -> Rect {
        let w = (self.w + dx * 2.0).max(0.0);
        let h = (self.h + dy * 2.0).max(0.0);
        let c = self.center();
        rect(c.x - w / 2.0, c.y - h / 2.0, w, h)
    }
    /// The rectangle without the space at its sides.
    pub fn inset(&self, i: Insets) -> Rect {
        rect(
            self.x + i.left,
            self.y + i.top,
            (self.w - i.left - i.right).max(0.0),
            (self.h - i.top - i.bottom).max(0.0),
        )
    }
    /// The rectangle moved by `d`.
    pub fn translate(&self, d: Vec2) -> Rect {
        rect(self.x + d.x, self.y + d.y, self.w, self.h)
    }
    /// The mirror image in an area that is `width` wide and starts at 0. Doing it twice
    /// leads back.
    pub fn mirrored(&self, width: f32) -> Rect {
        rect(width - self.x - self.w, self.y, self.w, self.h)
    }
    /// Scales around the rectangle's own centre.
    pub fn scale_centered(&self, sx: f32, sy: f32) -> Rect {
        Rect::from_center_size(self.center(), size(self.w * sx, self.h * sy))
    }
    /// The rectangle on the way to `o`, at `t` from 0 to 1.
    pub fn lerp(&self, o: &Rect, t: f32) -> Rect {
        let l = |a: f32, b: f32| a + (b - a) * t;
        rect(l(self.x, o.x), l(self.y, o.y), l(self.w, o.w), l(self.h, o.h))
    }
}

/// Which way an interface runs. See the guide on right-to-left languages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LayoutDirection {
    /// For English and most other languages.
    #[default]
    LeftToRight,
    /// For Arabic, Hebrew, Persian, Urdu and others.
    RightToLeft,
}
impl LayoutDirection {
    /// Whether it is [`LayoutDirection::RightToLeft`].
    pub fn is_rtl(self) -> bool {
        self == LayoutDirection::RightToLeft
    }
}

/// Space on each side of a rectangle. Left and right are swapped in a right-to-left interface.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Insets {
    /// No space.
    pub const ZERO: Insets = Insets::all(0.0);
    /// The same space on all sides.
    pub const fn all(v: f32) -> Self {
        Insets { top: v, right: v, bottom: v, left: v }
    }
    /// Horizontal then vertical.
    pub const fn xy(x: f32, y: f32) -> Self {
        Insets { top: y, right: x, bottom: y, left: x }
    }
    /// Space for each side, clockwise from the top.
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Insets { top, right, bottom, left }
    }
    /// Left and right together.
    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }
    /// Top and bottom together.
    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }
    /// With left and right swapped.
    pub fn mirrored(self) -> Self {
        Insets { left: self.right, right: self.left, ..self }
    }
}
impl From<f32> for Insets {
    fn from(v: f32) -> Self {
        Insets::all(v)
    }
}
impl From<(f32, f32)> for Insets {
    /// `(horizontal, vertical)`
    fn from((x, y): (f32, f32)) -> Self {
        Insets::xy(x, y)
    }
}
impl From<(f32, f32, f32, f32)> for Insets {
    /// `(top, right, bottom, left)`
    fn from((t, r, b, l): (f32, f32, f32, f32)) -> Self {
        Insets::new(t, r, b, l)
    }
}

/// Corner radii, clockwise from the top left. Corners are drawn with continuous
/// curvature and become circular as they approach a capsule.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

impl Corners {
    /// Square corners.
    pub const ZERO: Corners = Corners::all(0.0);
    /// Large enough to turn any shape into a capsule.
    pub const CAPSULE: Corners = Corners::all(1.0e5);
    /// The same radius at all corners.
    pub const fn all(r: f32) -> Self {
        Corners { tl: r, tr: r, br: r, bl: r }
    }
    /// A radius for each corner, clockwise from the top left.
    pub const fn new(tl: f32, tr: f32, br: f32, bl: f32) -> Self {
        Corners { tl, tr, br, bl }
    }
    /// Round at the top and square at the bottom.
    pub const fn top(r: f32) -> Self {
        Corners::new(r, r, 0.0, 0.0)
    }
    /// Round at the bottom and square at the top.
    pub const fn bottom(r: f32) -> Self {
        Corners::new(0.0, 0.0, r, r)
    }
    /// Changes every radius.
    pub fn map(self, f: impl Fn(f32) -> f32) -> Self {
        Corners::new(f(self.tl), f(self.tr), f(self.br), f(self.bl))
    }
    /// Radii for a shape inset by `d` that stays concentric with this one.
    pub fn concentric(self, d: f32) -> Self {
        self.map(|r| (r - d).max(0.0))
    }
    /// With left and right swapped.
    pub fn mirrored(self) -> Self {
        Corners::new(self.tr, self.tl, self.bl, self.br)
    }
    /// The radii, clockwise from the top left.
    pub fn to_array(self) -> [f32; 4] {
        [self.tl, self.tr, self.br, self.bl]
    }
}
impl From<f32> for Corners {
    fn from(r: f32) -> Self {
        Corners::all(r)
    }
}
