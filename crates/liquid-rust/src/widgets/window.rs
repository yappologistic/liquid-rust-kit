//! Title bars, window buttons and window borders for apps that draw their own frame.
//!
//! Use these with [`App::integrated_title_bar`](crate::App::integrated_title_bar).

use crate::core::Core;
use crate::view::wrap;
use crate::words::tr;
use crate::{
    AccessCx, Animated, BuildCx, Color, Command, Constraints, Corners, Cursor, Edge, El, Env, Event, EventCx, LayoutCx,
    LayoutDirection, PaintCx, Point, PointerButton, PressState, Scene, Size, Spring, Toolbar, View, Widget, impl_view,
    pt, rect, row, size, spacer, toolbar,
};

/// A title bar for a window without one: it moves the window when dragged, maximises it
/// when double-clicked and holds the window buttons where the platform has them.
///
/// It is a [`toolbar`] that acts as [`window_bar`](Toolbar::window_bar), so it can hold
/// controls too.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// # let content = text("Hello");
/// column((title_bar("Notes"), content.flex(1.0))).items(Align::Stretch)
/// # }
/// ```
pub fn title_bar<S: 'static>(title: impl Into<String>) -> Toolbar<S> {
    toolbar(title).window_bar().compact()
}

/// Lets the user move the window by dragging the empty parts of `child`, and maximise it
/// with a double click, or do what they have chosen for that in the settings of macOS. A
/// right click opens the system's menu for the window.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// window_drag_area(row((text("Player"), spacer(), window_controls())).padding(8.0))
/// # }
/// ```
pub fn window_drag_area<S: 'static>(child: impl View<S>) -> El<S> {
    wrap(child, DragArea)
}
struct DragArea;
impl<S: 'static> Widget<S> for DragArea {
    /// Where the button went down.
    type State = Option<Point>;
    fn event(&mut self, st: &mut Option<Point>, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                cx.stop();
                if p.clicks == 2 {
                    if let Some(c) = crate::system::on_double_click() {
                        cx.cx().command(c);
                    }
                } else {
                    *st = Some(p.pos);
                    cx.capture_pointer();
                }
            }
            Event::PointerDown(p) if p.button == PointerButton::Secondary => {
                cx.stop();
                cx.capture_pointer();
            }
            Event::PointerUp(p) if p.button == PointerButton::Secondary => cx.cx().command(Command::ShowWindowMenu),
            Event::PointerMove(p) if st.is_some_and(|s| s.distance(p.pos) > 3.0) => {
                *st = None;
                // The window system takes over, and the release never arrives here.
                cx.release_pointer();
                cx.cx().command(Command::DragWindow);
            }
            Event::PointerUp(_) | Event::PointerCancel => *st = None,
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}

/// How [`window_controls`] look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowControlsStyle {
    /// The system draws the buttons itself, so only leave room for them.
    Native,
    /// Wide rectangles that touch the corner of the window, as on Windows.
    Flush,
    /// Small circles, as on many Linux desktops.
    Round,
}
impl WindowControlsStyle {
    /// What fits the current platform.
    pub fn platform() -> Self {
        if cfg!(target_os = "macos") {
            WindowControlsStyle::Native
        } else if cfg!(windows) {
            WindowControlsStyle::Flush
        } else {
            WindowControlsStyle::Round
        }
    }
}

/// Minimise, maximise and close buttons. Create them with [`window_controls`].
#[must_use]
pub struct WindowControls {
    style: WindowControlsStyle,
}

/// The buttons that minimise, maximise and close the window. [`title_bar`] and
/// [`Toolbar::window_bar`] include them already.
///
/// On macOS, where the system draws the buttons, this is an empty view of their size.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// row((text("Player"), spacer(), window_controls()))
/// # }
/// ```
pub fn window_controls() -> WindowControls {
    WindowControls { style: WindowControlsStyle::platform() }
}
impl WindowControls {
    /// Overrides the look that fits the platform.
    pub fn style(mut self, s: WindowControlsStyle) -> Self {
        self.style = s;
        self
    }
}
impl_view!(WindowControls);

/// Whether the window's buttons are at the end where the interface starts, above a sidebar.
/// They stay where the system has them, on the left on macOS and on the right elsewhere,
/// whichever way the interface runs.
pub(crate) fn controls_lead(env: &Env) -> bool {
    cfg!(target_os = "macos") != env.direction.is_rtl()
}

/// A strip above the content of a sidebar that is beneath the window's buttons.
pub(crate) fn sidebar_strip<S: 'static>() -> El<S> {
    let controls = match WindowControlsStyle::platform() {
        WindowControlsStyle::Native => return window_drag_area(().height(36.0).fill_width()),
        WindowControlsStyle::Flush => window_controls().el(),
        WindowControlsStyle::Round => window_controls().padding((0.0, 0.0, 0.0, 14.0)),
    };
    window_drag_area(row((controls, spacer())).height(36.0).fill_width())
}

/// The space macOS needs for its window buttons.
const NATIVE: Size = size(78.0, 36.0);

impl<S: 'static> Widget<S> for WindowControls {
    type State = ();
    fn env(&self, env: &mut Env) {
        // The order of the buttons is the system's.
        env.direction = LayoutDirection::LeftToRight;
    }
    fn build(&mut self, _: &mut (), cx: &mut BuildCx<S>) {
        if self.style != WindowControlsStyle::Native {
            let maximized = cx.core.maximized;
            for action in [Command::Minimize, Command::ToggleMaximize, Command::CloseWindow] {
                cx.children.push(El::new(WindowButton { action, maximized, round: self.is_round() }));
            }
        }
    }
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let (each, gap) = match self.style {
            // They come with the menu bar when the window fills the screen.
            WindowControlsStyle::Native if cx.core.fullscreen => return c.clamp(size(0.0, NATIVE.h)),
            WindowControlsStyle::Native => return c.clamp(NATIVE),
            WindowControlsStyle::Flush => (size(46.0, 32.0), 0.0),
            WindowControlsStyle::Round => (size(24.0, 24.0), 10.0),
        };
        let n = cx.child_count();
        for i in 0..n {
            cx.layout_child(i, Constraints::tight(each));
            cx.place_child(i, pt(i as f32 * (each.w + gap), 0.0));
        }
        c.clamp(size(n as f32 * (each.w + gap) - gap, each.h))
    }
}
impl WindowControls {
    fn is_round(&self) -> bool {
        self.style == WindowControlsStyle::Round
    }
}

struct WindowButton {
    action: Command,
    maximized: bool,
    round: bool,
}
impl WindowButton {
    fn label(&self) -> &'static str {
        match self.action {
            Command::Minimize => "Minimize",
            Command::ToggleMaximize if self.maximized => "Restore",
            Command::ToggleMaximize => "Maximize",
            _ => "Close",
        }
    }
    /// Thin glyphs on whole pixels, sharper than scaled icons at this size.
    fn glyph(&self, scene: &mut Scene, c: Point, half: f32, w: f32, color: Color) {
        match self.action {
            Command::Minimize => scene.fill(rect(c.x - half, c.y - w / 2.0, half * 2.0, w), w / 2.0, color),
            Command::ToggleMaximize if self.maximized => {
                let s = half * 2.0 - 2.0;
                scene.stroke(rect(c.x - half, c.y - half + 2.0, s, s), 1.5, w, color);
                // The window behind shows only its top and right edges.
                let (l, t, r, b) = (c.x - half + 3.0, c.y - half + w / 2.0, c.x + half - w / 2.0, c.y + half - 3.0);
                scene.line(pt(l, t), pt(r, t), w, color);
                scene.line(pt(r, t), pt(r, b), w, color);
            }
            Command::ToggleMaximize => {
                scene.stroke(rect(c.x - half, c.y - half, half * 2.0, half * 2.0), 1.5, w, color)
            }
            _ => {
                let h = half - 0.3;
                scene.line(c - pt(h, h), c + pt(h, h), w, color);
                scene.line(c + pt(-h, h), c + pt(h, -h), w, color);
            }
        }
    }
}
impl<S: 'static> Widget<S> for WindowButton {
    type State = PressState;
    fn layout(&mut self, _: &mut PressState, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, st: &mut PressState, cx: &mut PaintCx<S>) {
        let (press, hover) = st.animate(cx);
        let r = cx.bounds();
        let k = cx.theme().colors.clone();
        let label = cx.env().label();
        let mut color = label.fade(if cx.is_window_active() { 0.85 } else { 0.4 });
        if self.round {
            let rest = if cx.is_window_active() { k.secondary_fill } else { k.tertiary_fill };
            cx.scene.fill(r, Corners::CAPSULE, rest.mix(k.fill, hover).mix(label.alpha(0.3), press * 0.5));
            if cx.theme().increase_contrast {
                cx.scene.stroke(r, Corners::CAPSULE, 1.0, k.tertiary_label);
            }
        } else if self.action == Command::CloseWindow {
            let red = Color::hex(0xC42B1C);
            cx.scene.fill(r, 0.0, red.alpha(hover * (1.0 - press * 0.2)));
            color = color.mix(Color::WHITE, hover);
        } else {
            cx.scene.fill(r, 0.0, label.alpha(hover * 0.07 + press * 0.05));
            if self.action == Command::ToggleMaximize {
                cx.core.maximize_button = Some(r);
            }
        }
        let half = if self.round { 4.5 } else { 5.0 };
        let w = if self.round { 1.4 } else { 1.0 };
        self.glyph(cx.scene, r.center(), half, w, color);
    }
    fn event(&mut self, st: &mut PressState, cx: &mut EventCx<S>, e: &Event) {
        if st.event(cx, e) {
            cx.cx().command(self.action.clone());
        }
    }
    fn access(&self, _: &PressState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Button, tr(self.label()));
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
}

/// Gives a window without system decorations its shape. Create one with [`window_frame`].
#[must_use]
pub struct WindowFrame<S: 'static> {
    content: El<S>,
    radius: f32,
    resizable: bool,
}

/// Wraps the whole interface of a window that has no system decorations: adds rounded
/// corners, a hairline border, the background, edges for resizing and, on X11, a shadow.
///
/// For use with an [integrated title bar](crate::App::integrated_title_bar). A window that is
/// maximised, tiled or fills the screen is square. On Windows 11 the system rounds the corners, in its own way, and
/// Windows 10 leaves them square, unless the window is
/// [transparent](crate::Backdrop::Transparent). On macOS the system does all of this and
/// the content is returned unchanged.
///
/// ```
/// # use liquid_rust::*;
/// # struct State;
/// # fn content(_: &State, _: &ViewCx) -> El<State> { spacer() }
/// # fn app(state: State) -> App<State> {
/// App::new(state, |app, cx| window_frame(content(app, cx)).el()).integrated_title_bar()
/// # }
/// ```
pub fn window_frame<S: 'static>(content: impl View<S>) -> WindowFrame<S> {
    WindowFrame { content: content.el(), radius: 14.0, resizable: true }
}
impl<S: 'static> WindowFrame<S> {
    /// Corner radius while the window is not maximised, where the system leaves the
    /// corners to the app.
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    /// Leaves out the resize edges, for windows of a fixed size.
    pub fn resizable(mut self, r: bool) -> Self {
        self.resizable = r;
        self
    }
}
impl<S: 'static> View<S> for WindowFrame<S> {
    fn el(self) -> El<S> {
        if cfg!(target_os = "macos") {
            return self.content;
        }
        El::with_children(FrameBox { radius: self.radius, resizable: self.resizable }, vec![self.content])
    }
}

struct FrameBox {
    radius: f32,
    resizable: bool,
}
/// How far inside the window its edges can be grabbed.
const GRIP: f32 = 5.0;
const CORNER: f32 = 12.0;
/// The same if they can be grabbed from outside too, and how far out.
const GRIP_INSIDE: f32 = 2.0;
const CORNER_INSIDE: f32 = 8.0;
const GRIP_OUTSIDE: f32 = 10.0;
/// How strong the shadow of a window is that is not the active one.
const IDLE_SHADOW: f32 = 0.5;
/// Corners come last, so that they win where they overlap edges.
const GRIPS: [(Option<Edge>, Option<Edge>); 8] = [
    (Some(Edge::Left), None),
    (Some(Edge::Right), None),
    (None, Some(Edge::Top)),
    (None, Some(Edge::Bottom)),
    (Some(Edge::Left), Some(Edge::Top)),
    (Some(Edge::Right), Some(Edge::Top)),
    (Some(Edge::Left), Some(Edge::Bottom)),
    (Some(Edge::Right), Some(Edge::Bottom)),
];

/// Whether the window does not touch anything.
fn is_free(core: &Core) -> bool {
    !(core.maximized || core.tiled || core.fullscreen)
}

impl<S: 'static> Widget<S> for FrameBox {
    /// The strength of the shadow.
    type State = Animated<f32>;
    fn build(&mut self, _: &mut Animated<f32>, cx: &mut BuildCx<S>) {
        cx.core.framed = true;
        if self.resizable && !cx.core.maximized && !cx.core.fullscreen {
            cx.core.grip = if is_free(cx.core) { cx.core.margin.min(GRIP_OUTSIDE) } else { 0.0 };
            cx.children.extend(GRIPS.map(|(h, v)| El::new(ResizeGrip(h, v))));
        }
    }
    fn layout(&mut self, _: &mut Animated<f32>, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let s = cx.layout_child(0, c);
        let out = cx.core.grip;
        let (edge, corner) = if out > 0.0 { (GRIP_INSIDE, CORNER_INSIDE) } else { (GRIP, CORNER) };
        for (i, (h, v)) in (1..cx.child_count()).zip(GRIPS) {
            let thick = if h.is_some() && v.is_some() { corner } else { edge };
            let span = |edge: Option<Edge>, len: f32| match edge {
                None => (0.0, len),
                Some(Edge::Left | Edge::Top) => (-out, out + thick),
                Some(Edge::Right | Edge::Bottom) => (len - thick, thick + out),
            };
            let ((x, w), (y, h)) = (span(h, s.w), span(v, s.h));
            cx.layout_child(i, Constraints::tight(size(w, h)));
            cx.place_child(i, pt(x, y));
        }
        s
    }
    fn paint(&mut self, st: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        let free = is_free(cx.core);
        let radius = if free && cx.core.round_corners { self.radius } else { 0.0 };
        if free && (cx.core.shadowed || cx.core.margin > 0.0) {
            let strength = cx.fade(st, if cx.is_window_active() { 1.0 } else { IDLE_SHADOW }, Spring::SMOOTH);
            cx.core.shadow = (radius, strength);
        } else {
            cx.core.shadow = (0.0, 0.0);
        }
        let bg = cx.theme().colors.background.fade(cx.core.frame_opacity);
        cx.scene.fill(r, radius, bg);
        cx.scene.push_clip(r, radius);
        cx.paint_child(0);
        cx.scene.pop_clip();
        if radius > 0.0 {
            let dark = cx.theme().is_dark();
            let line = if dark { Color::white(0.16) } else { Color::black(0.16) };
            let px = 1.0 / cx.scale_factor();
            cx.scene.stroke(r, radius, px.max(0.5), line);
        }
    }
}

struct ResizeGrip(Option<Edge>, Option<Edge>);
impl<S: 'static> Widget<S> for ResizeGrip {
    /// Whether left and right are swapped.
    type State = bool;
    fn layout(&mut self, rtl: &mut bool, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        *rtl = cx.env().direction.is_rtl();
        c.max
    }
    fn event(&mut self, _: &mut bool, cx: &mut EventCx<S>, e: &Event) {
        if let Event::PointerDown(p) = e
            && p.button == PointerButton::Primary
        {
            cx.stop();
            // The system is told about real edges.
            let h = if cx.env().direction.is_rtl() { self.0.map(Edge::mirrored) } else { self.0 };
            cx.cx().command(Command::ResizeWindow(h, self.1));
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn cursor(&self, rtl: &bool) -> Option<Cursor> {
        use Edge::*;
        Some(match (self.0, self.1) {
            (Some(h), Some(v)) if ((h, v) == (Left, Top) || (h, v) == (Right, Bottom)) != *rtl => Cursor::NwseResize,
            (Some(_), Some(_)) => Cursor::NeswResize,
            (Some(_), None) => Cursor::EwResize,
            _ => Cursor::NsResize,
        })
    }
}

// macOS draws frames itself.
#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;
    use crate::core::Input;
    use crate::{Harness, button};

    /// A window with room for a shadow, as on X11.
    fn window() -> Harness<()> {
        let view = |_: &(), _: &crate::ViewCx| window_frame(button("Top left").fill_width()).el();
        let mut h = Harness::with_size((), 300.0, 200.0, view);
        h.ui.core.margin = 40.0;
        h.update(|_| ());
        h.settle();
        h
    }
    /// Which edges are grabbed there.
    fn grabbed(h: &mut Harness<()>, x: f32, y: f32) -> Option<(Option<Edge>, Option<Edge>)> {
        h.commands.clear();
        h.move_to(pt(x, y));
        let tells =
            matches!(h.ui.core.cursor, Cursor::EwResize | Cursor::NsResize | Cursor::NwseResize | Cursor::NeswResize);
        h.press();
        h.release();
        let grabbed =
            h.commands.iter().find_map(|c| if let Command::ResizeWindow(h, v) = c { Some((*h, *v)) } else { None });
        assert_eq!(tells, grabbed.is_some(), "the cursor tells");
        grabbed
    }

    #[test]
    fn edges_are_grabbed_in_the_margin_and_leave_the_content_alone() {
        use Edge::*;
        let mut h = window();
        assert_eq!(grabbed(&mut h, -8.0, 100.0), Some((Some(Left), None)));
        assert_eq!(grabbed(&mut h, 308.0, 100.0), Some((Some(Right), None)));
        assert_eq!(grabbed(&mut h, 150.0, 208.0), Some((None, Some(Bottom))));
        assert_eq!(grabbed(&mut h, -8.0, -8.0), Some((Some(Left), Some(Top))));
        assert_eq!(grabbed(&mut h, 5.0, 100.0), None, "a scroll bar may be here");
        assert_eq!(grabbed(&mut h, -12.0, 100.0), None);
        // Without a margin there is only the inside.
        h.ui.core.margin = 0.0;
        h.update(|_| ());
        assert_eq!(grabbed(&mut h, 4.0, 100.0), Some((Some(Left), None)));
        assert_eq!(grabbed(&mut h, -8.0, 100.0), None);
    }

    #[test]
    fn the_shadow_is_stronger_while_the_window_is_active_and_gone_when_it_touches_something() {
        let mut h = window();
        assert_eq!(h.ui.core.shadow, (14.0, 1.0));
        h.input(Input::WindowActive(false));
        assert!(h.is_animating());
        h.settle();
        assert_eq!(h.ui.core.shadow, (14.0, IDLE_SHADOW));
        h.input(Input::Maximized(true));
        assert_eq!((h.ui.core.shadow, h.ui.core.grip), ((0.0, 0.0), 0.0));
        assert_eq!(grabbed(&mut h, 2.0, 100.0), None);
        h.input(Input::Maximized(false));
        assert_eq!(h.ui.core.shadow.0, 14.0);

        h.ui.core.tiled = true;
        h.update(|_| ());
        assert_eq!(h.ui.core.shadow, (0.0, 0.0));
        assert_eq!(grabbed(&mut h, 2.0, 100.0), Some((Some(Edge::Left), None)), "it can still be resized");
        assert_eq!(grabbed(&mut h, -8.0, 100.0), None);
        (h.ui.core.tiled, h.ui.core.fullscreen) = (false, true);
        h.update(|_| ());
        assert_eq!(h.ui.core.shadow, (0.0, 0.0));
        assert_eq!(grabbed(&mut h, 2.0, 100.0), None);
    }

    #[test]
    fn only_the_system_knows_of_the_margin() {
        let mut h = window();
        assert_eq!(h.ui.core.window, size(300.0, 200.0));
        assert_eq!(h.get("Top left").rect.x, 0.0);
        h.click_label("Top left");
        let tree = accesskit_consumer::Tree::new(h.access_tree(), true);
        let root = tree.state().root();
        let b = root.children().next().unwrap().bounding_box().unwrap();
        assert_eq!((b.x0, b.y0, b.x1), (40.0, 40.0, 340.0), "in the whole window");
    }
}
