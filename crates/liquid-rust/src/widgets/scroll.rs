//! Scrolling with momentum, rubber banding and indicators that fade out.

use std::cell::Cell;
use std::rc::Rc;

use crate::{
    AccessCx, Animated, Constraints, Edge, El, Env, Event, EventCx, Insets, LayoutCx, PaintCx, Point, PointerButton,
    Rect, ScrollStep, Size, Spring, View, WheelPhase, Widget, pt, rect, size,
};

/// Makes content scrollable. Create one with [`scroll`].
pub struct Scroll<S: 'static> {
    child: El<S>,
    x: bool,
    y: bool,
    inset: Insets,
    top_fade: f32,
    bottom_fade: f32,
    indicators: bool,
    offset: Option<Rc<Cell<Point>>>,
    label: String,
}

/// Scrolls vertically.
///
/// The keyboard scrolls as well: the arrow and page keys, Space, Home and End do so while the
/// focus is inside and nothing there needs them, or while nothing has the focus and this is in
/// the middle of the window. If there is nothing inside that takes focus, the Tab key stops at
/// the area itself.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { lines: Vec<String> }
/// # fn view(app: &App) -> impl View<App> {
/// scroll(column(app.lines.iter().map(text)).padding(20.0))
/// # }
/// ```
pub fn scroll<S: 'static>(child: impl View<S>) -> Scroll<S> {
    Scroll {
        child: child.el(),
        x: false,
        y: true,
        inset: Insets::ZERO,
        top_fade: 0.0,
        bottom_fade: 0.0,
        indicators: true,
        offset: None,
        label: String::new(),
    }
}
impl<S: 'static> Scroll<S> {
    /// Scrolls sideways instead.
    pub fn horizontal(mut self) -> Self {
        (self.x, self.y) = (true, false);
        self
    }
    /// Scrolls in both directions.
    pub fn both(mut self) -> Self {
        (self.x, self.y) = (true, true);
        self
    }
    /// Empty space around the content that scrolls with it. Lets content start below
    /// a floating bar and still scroll beneath it.
    pub fn content_inset(mut self, i: impl Into<Insets>) -> Self {
        self.inset = i.into();
        self
    }
    /// Blurs content that has scrolled within this distance of the top or bottom, as
    /// it passes beneath floating bars.
    pub fn edge_fade(mut self, top: f32, bottom: f32) -> Self {
        (self.top_fade, self.bottom_fade) = (top, bottom);
        self
    }
    /// What screen readers call the area. Worth having if there are no controls inside, so
    /// that the Tab key stops here.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = l.into();
        self
    }
    pub fn hide_indicators(mut self) -> Self {
        self.indicators = false;
        self
    }
    /// Writes the scroll offset to `cell` whenever the area is painted. Widgets painted
    /// after it can read it to move along, as a title that collapses does.
    pub fn offset_into(mut self, cell: Rc<Cell<Point>>) -> Self {
        self.offset = Some(cell);
        self
    }
}
impl<S: 'static> View<S> for Scroll<S> {
    fn el(self) -> El<S> {
        let Scroll { child, x, y, inset, top_fade, bottom_fade, indicators, offset, label } = self;
        El::with_children(
            ScrollBox { x, y, inset, fades: (top_fade, bottom_fade), indicators, offset, label },
            vec![child],
        )
    }
}

struct ScrollBox {
    x: bool,
    y: bool,
    inset: Insets,
    fades: (f32, f32),
    indicators: bool,
    offset: Option<Rc<Cell<Point>>>,
    label: String,
}

// ---- physics -----------------------------------------------------------------

/// How far something follows a finger that has pulled it `d` beyond its end. It resists
/// more and more, and never moves further than `most`.
pub(crate) fn rubber(d: f32, most: f32) -> f32 {
    d * SLACK * most / (most + SLACK * d.abs())
}
/// The pull that leads to a distance of `d`, the inverse of [`rubber`].
pub(crate) fn unrubber(d: f32, most: f32) -> f32 {
    let d = d.clamp(-0.99 * most, 0.99 * most);
    d * most / (SLACK * (most - d.abs()))
}
/// How far something follows a finger that has moved `d`, if the first `slack` of it was
/// needed to tell what the finger wants. It starts without a jump, and has caught up with
/// the finger a little later.
pub(crate) fn catch_up(d: f32, slack: f32) -> f32 {
    let beyond = d * slack.signum() - slack.abs();
    d - slack * (1.0 - beyond / 32.0).clamp(0.0, 1.0)
}
/// The share of a small pull that is followed.
const SLACK: f32 = 0.55;

/// Where a finger has pulled an offset, had nothing resisted.
fn free(off: f32, max: f32, view: f32) -> f32 {
    let end = off.clamp(0.0, max);
    if off == end { off } else { end + unrubber(off - end, view.max(1.0)) }
}
/// Where an offset is after a pull to `to`.
fn rest(to: f32, max: f32, view: f32) -> f32 {
    let end = to.clamp(0.0, max);
    if to == end { to } else { end + rubber(to - end, view.max(1.0)) }
}

/// The share of its speed that content loses in a short time, per second.
const FRICTION: f32 = 2.0;
/// How far the arrow keys scroll, and how much of a page the page keys leave.
const LINE: f32 = 40.0;
/// Content that is slower than this stops, in pixels per second.
const STOP: f32 = 12.0;
/// Returns content from beyond an end.
const BOUNCE: Spring = Spring::new(0.42, 1.0);

/// Lets one axis coast for `t` seconds, off the ends at 0 and `max` if it gets there.
/// Returns whether it still moves. Time is split exactly where it meets an end, so that the
/// result does not depend on the frame rate.
fn coast(off: &mut f32, v: &mut f32, max: f32, mut t: f32) -> bool {
    for _ in 0..4 {
        let end = if *off < 0.0 || *off == 0.0 && *v < 0.0 {
            0.0
        } else if *off > max || *off == max && *v > 0.0 {
            max
        } else if v.abs() <= STOP {
            break;
        } else {
            let end = if *v > 0.0 { max } else { 0.0 };
            let share = FRICTION * (end - *off) / *v;
            let hit = if share < 1.0 { -(1.0 - share).ln() / FRICTION } else { f32::INFINITY };
            if hit < t {
                (*off, *v, t) = (end, *v * (-FRICTION * hit).exp(), t - hit);
                continue;
            }
            let k = (-FRICTION * t).exp();
            *off += *v * (1.0 - k) / FRICTION;
            *v *= k;
            return true;
        };
        let x = *off - end;
        // Pushed back hard, it passes the end and coasts on.
        let w = std::f32::consts::TAU / BOUNCE.response;
        let b = *v + w * x;
        let back = -x / b;
        if x != 0.0 && back > 0.0 && back < t {
            (*off, *v, t) = (end, b * (-w * back).exp(), t - back);
            continue;
        }
        let (x, nv) = BOUNCE.step(x, *v, t);
        if x.abs() < 0.1 && nv.abs() < 5.0 {
            *off = end;
            break;
        }
        (*off, *v) = (end + x, nv);
        return true;
    }
    *v = 0.0;
    false
}

/// Where a finger has been lately, for the speed at which it lets go.
#[derive(Clone, Debug, Default)]
pub(crate) struct Trace(Vec<(f64, Point)>);
impl Trace {
    /// Seconds that count. Shorter ones would follow every tremble.
    const SPAN: f64 = 0.06;

    pub fn new(at: Point, now: f64) -> Self {
        Trace(vec![(now, at)])
    }
    pub fn add(&mut self, at: Point, now: f64) {
        while self.0.len() > 1 && self.0[1].0 < now - Self::SPAN {
            self.0.remove(0);
        }
        self.0.push((now, at));
    }
    /// Pixels per second, or none if the finger has rested since.
    pub fn velocity(&self, now: f64) -> Point {
        let (Some(a), Some(b)) = (self.0.first(), self.0.last()) else { return Point::ZERO };
        if now - b.0 > 0.08 || b.0 <= a.0 {
            return Point::ZERO;
        }
        (b.1 - a.1) / (b.0 - a.0).max(0.004) as f32
    }
}

/// The physics of one scrollable area. Public so that custom scrolling containers can
/// behave exactly like the built-in ones.
///
/// Offsets grow as content moves up and to the left.
#[derive(Default)]
pub struct ScrollState {
    pub offset: Point,
    pub viewport: Size,
    pub content: Size,
    /// Height of the content above and below the part described by `content`.
    beyond: (f64, f64),
    /// Where a notched wheel or a programmatic scroll is heading.
    glide: Option<Animated<Point>>,
    velocity: Point,
    flinging: bool,
    /// A finger or trackpad gesture is in progress.
    held: bool,
    /// The gesture in progress goes in a direction this area does not scroll.
    declined: bool,
    /// Momentum from the system has led to an end and is of no more use.
    spent: bool,
    last_time: Option<f64>,
    last_wheel: f64,
    active_until: f64,
    bar_alpha: Animated<f32>,
    bar_width: Animated<f32>,
    drag: Option<(bool, f32)>,
}

impl ScrollState {
    pub fn max_offset(&self) -> Point {
        pt((self.content.w - self.viewport.w).max(0.0), (self.content.h - self.viewport.h).max(0.0))
    }
    pub fn clamp(&self, p: Point) -> Point {
        let m = self.max_offset();
        pt(p.x.clamp(0.0, m.x), p.y.clamp(0.0, m.y))
    }
    pub fn is_moving(&self) -> bool {
        self.glide.is_some() || self.flinging || self.held
    }
    /// Whether fingers are scrolling.
    pub(crate) fn is_held(&self) -> bool {
        self.held
    }
    /// Scrolls to `to`, smoothly unless `jump` is set.
    pub fn scroll_to(&mut self, to: Point, jump: bool) {
        let to = self.clamp(to);
        self.flinging = false;
        if jump {
            self.offset = to;
            self.glide = None;
        } else if to != self.offset {
            let mut a = self.glide.take().unwrap_or_else(|| Animated::new(self.offset));
            a.set_target(to);
            self.glide = Some(a);
        }
    }
    /// Scrolls by keyboard. `covered` is the space that bars take up. Returns whether there
    /// was anything to scroll; if not, it is up to an outer scrollable.
    pub fn step(&mut self, s: ScrollStep, covered: Insets) -> bool {
        let to = self.glide.as_ref().and_then(Animated::target).unwrap_or(self.offset);
        let m = self.max_offset();
        // Some of a page stays visible, so that one finds the place to read on.
        let page = |view: f32| (view - LINE).max(view * 0.5).max(1.0);
        let (w, h) = (page(self.viewport.w - covered.horizontal()), page(self.viewport.h - covered.vertical()));
        let sideways = m.y <= 0.0;
        let to = self.clamp(match s {
            ScrollStep::Up => pt(to.x, to.y - LINE),
            ScrollStep::Down => pt(to.x, to.y + LINE),
            ScrollStep::Left => pt(to.x - LINE, to.y),
            ScrollStep::Right => pt(to.x + LINE, to.y),
            ScrollStep::PageUp if sideways => pt(to.x - w, to.y),
            ScrollStep::PageDown if sideways => pt(to.x + w, to.y),
            ScrollStep::PageUp => pt(to.x, to.y - h),
            ScrollStep::PageDown => pt(to.x, to.y + h),
            ScrollStep::Start if sideways => Point::ZERO,
            ScrollStep::End if sideways => m,
            ScrollStep::Start => pt(to.x, 0.0),
            ScrollStep::End => pt(to.x, m.y),
        });
        if to == self.offset && !self.is_moving() {
            return false;
        }
        self.scroll_to(to, false);
        true
    }
    /// Scrolls just far enough to show `r`, given in content coordinates.
    pub fn reveal(&mut self, r: Rect, margin: f32) {
        let axis = |off: f32, view: f32, lo: f32, hi: f32| {
            if lo - margin < off {
                lo - margin
            } else if hi + margin > off + view {
                (hi + margin - view).min(lo - margin)
            } else {
                off
            }
        };
        let to = pt(
            axis(self.offset.x, self.viewport.w, r.x, r.right()),
            axis(self.offset.y, self.viewport.h, r.y, r.bottom()),
        );
        self.scroll_to(to, false);
    }
    /// Moves the position without disturbing motion or a gesture, because content above
    /// what is visible became `dy` taller.
    pub fn shift(&mut self, dy: f32) {
        self.offset.y += dy;
        if let Some(g) = &mut self.glide {
            g.shift(pt(0.0, dy));
        }
    }
    /// Declares content above and below the part that `offset` and `content` describe.
    /// `f32` cannot place pixels in content that is millions of pixels tall, so long
    /// lists describe a part around the current position and move it along when needed.
    pub fn set_beyond(&mut self, above: f64, below: f64) {
        self.beyond = (above, below);
    }
    /// The vertical position within the whole content.
    pub fn position(&self) -> f64 {
        self.beyond.0 + self.offset.y as f64
    }
    /// The vertical position that a programmatic scroll or wheel is heading for.
    pub(crate) fn destination(&self) -> f64 {
        let to = self.glide.as_ref().and_then(Animated::target).unwrap_or(self.offset);
        self.beyond.0 + to.y as f64
    }
    /// Keeps the position valid after the content or viewport changed size.
    pub fn set_sizes(&mut self, viewport: Size, content: Size) {
        let changed = self.viewport != viewport || self.content != content;
        (self.viewport, self.content) = (viewport, content);
        if changed {
            self.fit();
        }
    }
    fn fit(&mut self) {
        if self.max_offset() == Point::ZERO {
            // There is nothing left to scroll, so whatever was going on is over.
            (self.glide, self.flinging, self.held) = (None, false, false);
        }
        let to = self.glide.as_ref().and_then(Animated::target);
        if let Some(to) = to.filter(|to| self.clamp(*to) != *to) {
            self.scroll_to(to, false);
        }
        if !self.is_moving() {
            self.offset = self.clamp(self.offset);
        }
    }
    /// Applies a wheel, trackpad or touch event. Returns whether it was used; if not,
    /// it should go to an outer scrollable.
    pub fn wheel(&mut self, e: &crate::WheelEvent, x: bool, y: bool, now: f64) -> bool {
        let m = self.max_offset();
        let (x, y) = (x && m.x > 0.0, y && m.y > 0.0);
        if !x && !y {
            // There may have been more when the fingers came down.
            if std::mem::take(&mut self.held) {
                (self.velocity, self.last_time) = (Point::ZERO, Some(now));
                self.flinging = self.clamp(self.offset) != self.offset;
                return true;
            }
            return false;
        }
        let mut d = -e.delta;
        // Shift turns a vertical wheel sideways; so does an area that only goes sideways.
        if !e.precise && d.x == 0.0 && x && (!y || e.mods.shift) {
            d = pt(d.y, 0.0);
        }
        if e.phase == WheelPhase::Began {
            self.declined = x != y && if x { d.y.abs() > d.x.abs() } else { d.x.abs() > d.y.abs() };
        }
        if self.declined && e.precise {
            let ends = std::mem::take(&mut self.held);
            self.flinging |= ends && self.clamp(self.offset) != self.offset;
            self.declined = e.phase != WheelPhase::Ended;
            return false;
        }
        let d = pt(if x { d.x } else { 0.0 }, if y { d.y } else { 0.0 });
        self.active_until = now + 0.9;
        match e.phase {
            WheelPhase::Began => {
                (self.held, self.flinging, self.glide) = (true, false, None);
                (self.velocity, self.last_wheel, self.spent) = (Point::ZERO, now, false);
                true
            }
            WheelPhase::Ended => {
                self.held = false;
                // Touch screens report a release velocity. Trackpads do not, and only
                // macOS keeps sending momentum events by itself.
                let v = if e.delta != Point::ZERO {
                    d
                } else if cfg!(target_os = "macos") || now - self.last_wheel > 0.08 {
                    Point::ZERO
                } else {
                    self.velocity
                };
                // Beyond an end the content is slower than the finger.
                let slope = |over: f32, view: f32| {
                    let left = 1.0 - (over.abs() / view.max(1.0)).min(1.0);
                    if over == 0.0 { 1.0 } else { SLACK * left * left }
                };
                let over = self.offset - self.clamp(self.offset);
                self.velocity = pt(v.x * slope(over.x, self.viewport.w), v.y * slope(over.y, self.viewport.h));
                self.last_time = Some(now);
                self.flinging = v.length() > 40.0 || self.clamp(self.offset) != self.offset;
                true
            }
            WheelPhase::Moved if e.precise => {
                let pause = now - self.last_wheel;
                let dt = pause.clamp(0.002, 0.1) as f32;
                self.last_wheel = now;
                self.velocity = self.velocity.lerp(d / dt, 1.0 - (-dt / 0.03).exp());
                self.glide = None;
                if self.held {
                    let pull = |off: f32, d: f32, max: f32, view: f32| rest(free(off, max, view) + d, max, view);
                    self.offset.x = pull(self.offset.x, d.x, m.x, self.viewport.w);
                    self.offset.y = pull(self.offset.y, d.y, m.y, self.viewport.h);
                    return true;
                }
                // Momentum that macOS adds after the fingers have left. It has done its part
                // once the content bounces off an end, or springs back from beyond it.
                if self.spent && pause < 0.1 {
                    return true;
                }
                self.spent = self.flinging && self.clamp(self.offset) != self.offset;
                if self.spent {
                    return true;
                }
                let to = self.clamp(self.offset + d);
                let used = to != self.offset;
                self.spent = used && to != self.offset + d;
                self.offset = to;
                self.flinging = self.spent;
                if self.spent {
                    let speed = |v: f32, off: f32, max: f32| {
                        if off <= 0.0 {
                            v.min(0.0)
                        } else if off >= max {
                            v.max(0.0)
                        } else {
                            0.0
                        }
                    };
                    self.velocity = pt(speed(self.velocity.x, to.x, m.x), speed(self.velocity.y, to.y, m.y));
                    self.last_time = Some(now);
                }
                used
            }
            WheelPhase::Moved => {
                let from = self.glide.as_ref().and_then(Animated::target).unwrap_or(self.offset);
                let to = self.clamp(from + d);
                if to == from {
                    return false;
                }
                self.scroll_to(to, false);
                if let Some(g) = &mut self.glide {
                    g.begin_at(now);
                }
                true
            }
        }
    }
    /// Advances momentum. Returns `true` while another frame is needed.
    pub fn tick(&mut self, now: f64) -> bool {
        let dt = self.last_time.map_or(0.0, |l| (now - l).clamp(0.0, 0.05)) as f32;
        self.last_time = Some(now);
        if let Some(g) = &mut self.glide {
            let moving = g.tick(now, Spring::new(0.3, 1.0));
            self.offset = g.value();
            if !moving {
                self.glide = None;
            }
        } else if self.flinging && !self.held {
            let m = self.max_offset();
            let x = coast(&mut self.offset.x, &mut self.velocity.x, m.x, dt);
            let y = coast(&mut self.offset.y, &mut self.velocity.y, m.y, dt);
            self.flinging = x || y;
        }
        let moving = self.glide.is_some() || self.flinging;
        if moving {
            self.active_until = now + 0.9;
        } else {
            self.last_time = None;
        }
        moving
    }
    /// The indicator's rectangle, if the content is larger than the viewport.
    fn bar(&self, view: Rect, vertical: bool, inset: Insets, width: f32) -> Option<Rect> {
        let m = self.max_offset();
        let (track, len, content, off, max) = if vertical {
            let beyond = (self.beyond.0 + self.beyond.1) as f32;
            let (content, max) = (self.content.h + beyond, m.y + beyond);
            (view.h - inset.vertical() - 6.0, self.viewport.h, content, self.position() as f32, max)
        } else {
            (view.w - inset.horizontal() - 6.0, self.viewport.w, self.content.w, self.offset.x, m.x)
        };
        if max <= 0.5 || track <= 30.0 {
            return None;
        }
        // The indicator is squeezed against the end while rubber banding.
        let over = (-off).max(off - max).max(0.0);
        let bar = (track * len / content - over).max(24.0);
        let at = (off / max).clamp(0.0, 1.0) * (track - bar);
        Some(if vertical {
            rect(view.right() - width - 3.0, view.y + inset.top + 3.0 + at, width, bar)
        } else {
            rect(view.x + inset.left + 3.0 + at, view.bottom() - width - 3.0, bar, width)
        })
    }
    /// Blurs content within these distances of the top and bottom of `view`. Call after
    /// painting the content.
    pub fn paint_fades<S: 'static>(&self, cx: &mut PaintCx<S>, view: Rect, (top_h, bottom_h): (f32, f32)) {
        let end = self.max_offset().y as f64 + self.beyond.0 + self.beyond.1;
        cx.core.scrolled(cx.node.id, view, self.position().clamp(0.0, end));
        let tint = cx.theme().colors.background.alpha(0.55);
        // The blur grows with the distance scrolled, so nothing changes abruptly.
        let top = (self.offset.y / 24.0).clamp(0.0, 1.0);
        let bottom = ((self.max_offset().y - self.offset.y) / 24.0).clamp(0.0, 1.0);
        if top_h > 0.0 && top > 0.0 {
            cx.scene.edge_blur(rect(view.x, view.y, view.w, top_h), Edge::Top, 6.0 * top, tint.fade(top));
        }
        if bottom_h > 0.0 && bottom > 0.0 {
            let f = rect(view.x, view.bottom() - bottom_h, view.w, bottom_h);
            cx.scene.edge_blur(f, Edge::Bottom, 6.0 * bottom, tint.fade(bottom));
        }
    }
    /// Draws the scroll indicators over `view`. Call from
    /// [`Widget::paint`] after the content.
    pub fn paint_bars<S: 'static>(&mut self, cx: &mut PaintCx<S>, view: Rect, inset: Insets) {
        let now = cx.now();
        let visible = self.held || self.drag.is_some() || self.active_until > now;
        if visible && !self.held && self.drag.is_none() {
            cx.wake_after(self.active_until - now + 0.01);
        }
        let mut alpha = std::mem::take(&mut self.bar_alpha);
        let mut width = std::mem::take(&mut self.bar_width);
        let a = cx.fade(&mut alpha, if visible { 1.0 } else { 0.0 }, Spring::new(0.25, 1.0));
        let w = cx.animate(&mut width, if self.drag.is_some() { 9.0 } else { 6.0 }, Spring::QUICK);
        (self.bar_alpha, self.bar_width) = (alpha, width);
        if a <= 0.01 {
            return;
        }
        let c = cx.theme().colors.label.alpha(0.42 * a);
        for v in [true, false] {
            if let Some(r) = self.bar(view, v, inset, w) {
                cx.scene.fill(r, crate::Corners::CAPSULE, c);
            }
        }
    }
    /// Forgets that an indicator is being dragged.
    pub(crate) fn let_go(&mut self) {
        self.drag = None;
    }
    /// Handles dragging an indicator, and shows it when the pointer comes near.
    /// Returns whether the event was used.
    pub fn bar_event<S: 'static>(&mut self, cx: &mut EventCx<S>, e: &Event, view: Rect, inset: Insets) -> bool {
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary && !p.touch => {
                if self.bar_alpha.value() < 0.3 {
                    return false;
                }
                for v in [true, false] {
                    if let Some(r) = self.bar(view, v, inset, 9.0)
                        && r.expand(4.0).contains(p.pos)
                    {
                        self.drag = Some((v, if v { p.pos.y - r.y } else { p.pos.x - r.x }));
                        self.glide = None;
                        self.flinging = false;
                        cx.lock_pointer();
                        cx.request_frame();
                        cx.stop();
                        return true;
                    }
                }
                false
            }
            Event::PointerMove(p) => {
                if let Some((v, grab)) = self.drag {
                    let (r, m) = (self.bar(view, v, inset, 9.0), self.max_offset());
                    if let Some(r) = r {
                        if v {
                            let track = view.h - inset.vertical() - 6.0 - r.h;
                            let t = (p.pos.y - grab - view.y - inset.top - 3.0) / track.max(1.0);
                            let max = self.beyond.0 + m.y as f64 + self.beyond.1;
                            self.offset.y = (t.clamp(0.0, 1.0) as f64 * max - self.beyond.0) as f32;
                        } else {
                            let track = view.w - inset.horizontal() - 6.0 - r.w;
                            let t = (p.pos.x - grab - view.x - inset.left - 3.0) / track.max(1.0);
                            self.offset.x = t.clamp(0.0, 1.0) * m.x;
                        }
                    }
                    cx.request_frame();
                    return true;
                }
                let m = self.max_offset();
                let near =
                    (m.y > 0.0 && view.right() - p.pos.x < 14.0) || (m.x > 0.0 && view.bottom() - p.pos.y < 14.0);
                if near {
                    self.active_until = cx.now() + 0.9;
                    cx.request_frame();
                }
                false
            }
            Event::PointerUp(_) | Event::PointerCancel if self.drag.is_some() => {
                self.drag = None;
                self.active_until = cx.now() + 0.9;
                cx.request_frame();
                true
            }
            _ => false,
        }
    }
}

impl ScrollBox {
    fn place(&self, st: &ScrollState) -> Point {
        pt(self.inset.left - st.offset.x, self.inset.top - st.offset.y)
    }
}
impl<S: 'static> Widget<S> for ScrollBox {
    type State = ScrollState;
    fn layout(&mut self, st: &mut ScrollState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let (iw, ih) = (self.inset.horizontal(), self.inset.vertical());
        let inner = Constraints::new(
            size(
                if self.x || !c.max.w.is_finite() { 0.0 } else { (c.min.w - iw).max(0.0) },
                if self.y || !c.max.h.is_finite() { 0.0 } else { (c.min.h - ih).max(0.0) },
            ),
            size(
                if self.x { f32::INFINITY } else { (c.max.w - iw).max(0.0) },
                if self.y { f32::INFINITY } else { (c.max.h - ih).max(0.0) },
            ),
        );
        let s = cx.layout_child(0, inner);
        let content = size(s.w + iw, s.h + ih);
        let own = c.clamp(content);
        // Stacks measure with unlimited space first. The position must survive that, so it
        // is only made valid once the final size is known, in `paint`.
        (st.viewport, st.content) = (own, content);
        cx.place_child(0, self.place(st));
        own
    }
    fn paint(&mut self, st: &mut ScrollState, cx: &mut PaintCx<S>) {
        st.fit();
        if st.tick(cx.now()) {
            cx.request_frame();
        }
        if let Some(o) = &self.offset {
            o.set(st.offset);
        }
        let r = cx.bounds();
        // Whole device pixels keep text sharp while it rests.
        let k = cx.scale_factor();
        let p = self.place(st);
        cx.place_child(0, pt((p.x * k).round() / k, (p.y * k).round() / k));
        cx.scene.push_clip(r, 0.0);
        cx.paint_children();
        cx.scene.pop_clip();
        st.paint_fades(cx, r, self.fades);
        if self.indicators {
            st.paint_bars(cx, r, self.inset);
        }
        // Inside, because there may be no space around it.
        cx.focus_ring(r.expand(-6.0), 8.0);
    }
    fn event(&mut self, st: &mut ScrollState, cx: &mut EventCx<S>, e: &Event) {
        let r = cx.bounds();
        match e {
            Event::Wheel(w) => {
                if st.wheel(w, self.x, self.y, cx.now()) {
                    cx.request_frame();
                    cx.stop();
                }
            }
            Event::ScrollIntoView(target) if !target.is_empty() => {
                let shift = st.offset - r.origin();
                let t = target.translate(shift);
                // Bars cover the inset area, so keep the target clear of it.
                let i = self.inset;
                st.reveal(rect(t.x - i.left, t.y - i.top, t.w + i.horizontal(), t.h + i.vertical()), 8.0);
                cx.request_frame();
            }
            Event::Scroll(s) => {
                if st.step(*s, self.inset) {
                    st.active_until = cx.now() + 0.9;
                    cx.request_frame();
                    cx.stop();
                }
            }
            _ => {
                if self.indicators {
                    st.bar_event(cx, e, r, self.inset);
                }
            }
        }
    }
    fn access(&self, st: &ScrollState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::ScrollView, self.label.clone());
        let m = st.max_offset();
        n.set_scroll_y(st.offset.y as f64);
        n.set_scroll_y_min(0.0);
        n.set_scroll_y_max(m.y as f64);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable_alone(&self, st: &ScrollState, _: &Env) -> bool {
        st.max_offset() != Point::ZERO
    }
    fn clips(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coasting_is_the_same_at_every_frame_rate() {
        // In the middle, into an end, and back from beyond one.
        for (off, v) in [(300.0, 900.0), (900.0, 2500.0), (-60.0, 0.0), (-10.0, 3000.0)] {
            let run = |steps: &[f32]| {
                let (mut x, mut speed, mut path) = (off, v, Vec::new());
                for (i, dt) in steps.iter().cycle().take(steps.len() * 30).enumerate() {
                    coast(&mut x, &mut speed, 1000.0, *dt);
                    if (i + 1) % steps.len() == 0 {
                        path.push(x);
                    }
                }
                path
            };
            let fine = run(&[1.0 / 240.0; 8]);
            for steps in [&[1.0 / 30.0][..], &[1.0 / 60.0; 2], &[1.0 / 120.0; 4], &[0.002, 0.013, 0.0183333]] {
                let far = run(steps).iter().zip(&fine).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(far < 0.2, "{off} {v}: {far} off with {steps:?}");
            }
        }
    }

    #[test]
    fn resistance_can_be_undone_and_followed_without_a_jump() {
        for d in [-300.0, -5.0, 0.0, 12.0, 80.0] {
            assert!((unrubber(rubber(d, 100.0), 100.0) - d).abs() < 0.01 * (1.0 + d.abs()));
        }
        for sign in [-1.0, 1.0] {
            let at = |d: f32| catch_up(d * sign, 4.0 * sign) * sign;
            assert_eq!((at(4.0), at(100.0)), (0.0, 100.0));
            let steps = (-40..400).map(|i| at((i + 1) as f32 * 0.25) - at(i as f32 * 0.25));
            assert!(steps.into_iter().all(|s| (0.2..0.3).contains(&s)));
        }
    }
    use crate::{Modifiers, WheelEvent};

    fn st() -> ScrollState {
        let mut s = ScrollState::default();
        s.set_sizes(size(100.0, 100.0), size(100.0, 1000.0));
        s
    }
    fn ev(dy: f32, precise: bool, phase: WheelPhase) -> WheelEvent {
        WheelEvent { pos: Point::ZERO, delta: pt(0.0, dy), precise, phase, mods: Modifiers::NONE }
    }
    fn settle(s: &mut ScrollState, mut now: f64) -> f32 {
        s.tick(now);
        while s.is_moving() {
            now += 0.016;
            s.tick(now);
            assert!(now < 30.0, "never settles");
        }
        s.offset.y
    }

    #[test]
    fn notches_add_up_and_stop_at_the_end() {
        let mut s = st();
        assert!(s.wheel(&ev(-50.0, false, WheelPhase::Moved), false, true, 0.0));
        assert!(s.wheel(&ev(-50.0, false, WheelPhase::Moved), false, true, 0.01));
        assert_eq!(settle(&mut s, 0.02), 100.0);
        s.wheel(&ev(-5000.0, false, WheelPhase::Moved), false, true, 5.0);
        assert_eq!(settle(&mut s, 5.0), 900.0);
        // At the end the event is left for an outer scrollable.
        assert!(!s.wheel(&ev(-50.0, false, WheelPhase::Moved), false, true, 9.0));
    }

    #[test]
    fn content_growing_above_does_not_disturb_a_glide() {
        let (mut a, mut b) = (st(), st());
        for s in [&mut a, &mut b] {
            s.scroll_to(pt(0.0, 400.0), false);
            s.tick(0.0);
            s.tick(0.05);
        }
        b.set_sizes(b.viewport, size(100.0, 1030.0));
        b.shift(30.0);
        for i in 0..100 {
            a.tick(0.06 + i as f64 * 0.016);
            b.tick(0.06 + i as f64 * 0.016);
            assert!((b.offset.y - a.offset.y - 30.0).abs() < 0.1);
        }
        assert_eq!(b.offset.y, 430.0);
    }

    #[test]
    fn the_indicator_covers_content_beyond_the_described_part() {
        let mut s = st();
        s.set_beyond(1.0e8, 1.0e8);
        s.offset.y = 450.0;
        let r = s.bar(rect(0.0, 0.0, 100.0, 106.0), true, Insets::ZERO, 6.0).unwrap();
        assert_eq!(r.h, 24.0, "a tiny part is visible");
        assert!((r.center().y - 53.0).abs() < 0.5, "{r:?}");
        assert_eq!(s.position(), 1.0e8 + 450.0);
    }

    #[test]
    fn a_scroll_view_that_shrinks_to_fit_a_stack_keeps_its_position() {
        use crate::*;
        let mut h = Harness::with_size(20, 200.0, 200.0, |n: &usize, _| {
            let rows: Vec<_> = (0..*n).map(|i| text("row").access_label(format!("row {i}")).height(30.0)).collect();
            column((text("title").height(40.0), scroll(column(rows).gap(0.0)))).gap(0.0).el()
        });
        h.wheel(h.get("row 1").rect.center(), -90.0);
        assert_eq!(h.get("row 3").rect.y, 40.0);
        h.input(Input::WindowActive(true));
        assert_eq!(h.get("row 3").rect.y, 40.0, "a rebuild keeps the position");
        h.state = 6;
        h.input(Input::WindowActive(true));
        assert_eq!(h.get("row 5").rect.bottom(), 200.0, "but it stays within the content");
    }

    #[test]
    fn overscroll_springs_back() {
        let mut s = st();
        s.wheel(&ev(0.0, true, WheelPhase::Began), false, true, 0.0);
        s.wheel(&ev(80.0, true, WheelPhase::Moved), false, true, 0.02);
        assert!(s.offset.y < 0.0 && s.offset.y > -80.0);
        s.wheel(&ev(0.0, true, WheelPhase::Ended), false, true, 0.5);
        assert_eq!(settle(&mut s, 0.5), 0.0);
    }

    #[test]
    fn flings_coast_and_stop_inside_the_content() {
        let mut s = st();
        s.wheel(&ev(0.0, true, WheelPhase::Began), false, true, 0.0);
        s.wheel(&ev(-800.0, true, WheelPhase::Ended), false, true, 0.1);
        let y = settle(&mut s, 0.1);
        assert!(y > 150.0 && y < 500.0, "{y}");
    }
}
