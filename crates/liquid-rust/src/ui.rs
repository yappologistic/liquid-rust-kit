//! Runs one window's interface: rebuilds, lays out, paints and routes input. It knows
//! nothing about the operating system, which is what makes headless tests possible.

mod drag;
mod grow;
mod menus;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use foldhash::HashSet;

use crate::core::{Clipboard, Command, Core, Cx, Input, LocalJob, Proxy, TouchPhase};
use crate::el::{Constraints, El, Id, Shared};
use crate::event::*;
use crate::overlay::{self, Entry, Flight, Placement, Transition};
use crate::wheel::{NOTCH, zoom};
use crate::widgets::editing::Edits;
use crate::widgets::scroll::Trace;
use crate::{
    Animated, Color, Edge, Env, LayoutDirection, Locale, Point, Rect, Scene, Settings, Size, Spring, SystemSettings,
    TextSystem, Theme, View, pt, rect,
};

/// What a view function can know about its surroundings. Rows of lists are built later, so
/// clone it, or only `cx.theme`, into their closures if they need it.
#[derive(Clone, Debug)]
pub struct ViewCx {
    /// Colours, text styles and materials for the appearance that is on.
    pub theme: Rc<Theme>,
    /// What the app has chosen, for showing it in the app's own preferences. See
    /// [`Cx::update_settings`](crate::Cx::update_settings).
    pub settings: Settings,
    /// The language of the interface, and how dates and numbers are written.
    pub locale: Rc<Locale>,
    /// Which way the interface runs.
    pub direction: LayoutDirection,
    /// Size of the window in logical pixels.
    pub size: Size,
    /// Whether the window fills the screen.
    pub maximized: bool,
    /// Whether the window is the one that the user works in.
    pub active: bool,
}
impl ViewCx {
    /// Narrower than 640 pixels, too narrow for a sidebar next to the content.
    pub fn is_compact(&self) -> bool {
        self.size.w < 640.0
    }
}

pub(crate) type ViewFn<S> = Rc<dyn Fn(&S, &ViewCx) -> El<S>>;
pub(crate) fn erase<S: 'static, V: View<S>>(view: impl Fn(&S, &ViewCx) -> V + 'static) -> ViewFn<S> {
    Rc::new(move |app, cx| view(app, cx).el())
}

const ROOT: Id = Id(1);

/// Which tree an element is in: the window itself or an overlay.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Layer {
    Root,
    Overlay(usize),
}

struct TouchState {
    id: u64,
    start: Point,
    last: Point,
    trace: Trace,
    panning: bool,
    /// When resting the finger here becomes a long press.
    hold_at: Option<f64>,
    /// Secondary once it has been a long press.
    button: PointerButton,
}
/// A trackpad or touch gesture that scrolls. It stays with the elements where it began,
/// even when they move away from under the pointer.
struct Gesture {
    /// Everything that was hit, topmost first, each from the root of its tree inwards.
    over: Vec<Vec<Id>>,
    pos: Point,
    /// How far the fingers went until now, while that is too little to tell the direction.
    unaimed: Option<Point>,
    /// What the fingers caught while it moved, until the direction is known.
    caught: Option<Id>,
    /// When the fingers left. macOS goes on with momentum of its own.
    left: Option<f64>,
}
/// Whether fingers that moved this far are clearly going somewhere.
pub(crate) fn is_aimed(way: Point) -> bool {
    let (x, y) = (way.x.abs(), way.y.abs());
    x.max(y) >= 6.0 || x.max(y) >= 2.0 && x.max(y) >= 2.0 * x.min(y)
}
type Circumstances = (
    (Option<Id>, bool, Option<Id>, Option<Id>, Option<Id>, Option<crate::widgets::drag::Place>),
    (bool, bool, bool, f32),
);

/// Elements that went away while they were in use. If they come back as they were, as the page
/// of a tab does, they hear how that ended.
struct Lost {
    ids: Vec<Id>,
    events: Vec<Event>,
}
/// Nobody loses more than a few at once. Most never come back.
const MAX_LOST: usize = 8;
/// What a notched wheel turned last. It goes on turning that until it rests, so that
/// neither the end of a list moves the page around it, nor does a list that comes under the
/// pointer hold up the page.
struct Turning {
    id: Id,
    pos: Point,
    sideways: bool,
    at: f64,
}
/// Seconds without a notch after which a wheel counts as resting.
const WHEEL_RESTS: f64 = 0.4;
/// How large anything is at least that a finger presses.
const FINGER: f32 = 44.0;
/// Seconds until a resting finger counts as a long press.
const LONG_PRESS: f64 = 0.5;

/// The picture that was there before light became dark, or the other way round.
struct OldLook {
    scene: Arc<Scene>,
    clear: Color,
    /// Where the new one spreads from.
    from: Point,
    left: Animated<f32>,
}

pub(crate) struct Ui<S: 'static> {
    pub core: Core,
    view: ViewFn<S>,
    root: Option<El<S>>,
    overlays: Vec<Entry<S>>,
    shared: Shared<S>,
    /// Shortcuts with the overlay they were declared in, if any.
    /// The overlay and the element they belong to come first.
    shortcuts: Vec<(Option<Id>, Id, Shortcut, crate::Action<S>)>,
    /// How many there have to be before it is worth looking for those that are gone.
    many_shortcuts: usize,
    rebuilt: bool,
    /// The tab order before the last rebuild, and what was next to the focus in it if the
    /// focused element is gone since then.
    tab_order: Vec<Id>,
    tab_from: Option<Id>,
    scene: Scene,
    pointer: Option<Point>,
    mods: Modifiers,
    last_click: Option<(f64, Point, PointerButton, u32)>,
    touch: Option<TouchState>,
    /// What has the pointer made something scroll that has not arrived yet.
    pulls: bool,
    /// From where the last finger came down to the small control that it was meant for.
    nudge: Point,
    gesture: Option<Gesture>,
    turning: Option<Turning>,
    lost: Vec<Lost>,
    /// What an input method is composing.
    composing: String,
    /// What was kept of it when the window became inactive. Some input methods send the same
    /// once more.
    kept: Option<String>,
    offer: Option<drag::Offer>,
    drag: Option<drag::Drag>,
    /// What had the focus before a menu took it. It is not told, since it gets the focus back.
    lender: Option<Id>,
    /// Alt is held and nothing else has been pressed since.
    alt_tap: bool,
    theme: Rc<Theme>,
    /// What the locale was made from.
    chosen_by: Option<(Settings, SystemSettings)>,
    /// What the window looked like before a change between light and dark, on which colour,
    /// and how much of that is left.
    old_look: Option<OldLook>,
    /// What was clicked last, where it was, and when.
    clicked: Option<(Id, Rect, f64)>,
    /// The panel that was pressed on its way, where, and how it was drawn then.
    held: Option<(Id, Point, Flight)>,
    /// Everything the last frame was painted for that no element is told about.
    painted_in: Option<Circumstances>,
    /// Panes of the window that F6 has left, and what had the focus in them.
    left_panes: Vec<(Id, Id)>,
}

impl<S: 'static> Ui<S> {
    pub fn new(view: ViewFn<S>, text: Rc<RefCell<TextSystem>>, proxy: Proxy<S>, clipboard: Clipboard) -> Self {
        Ui {
            core: Core::new(text, proxy, clipboard),
            view,
            root: None,
            overlays: Vec::new(),
            shared: Shared::default(),
            shortcuts: Vec::new(),
            many_shortcuts: 0,
            rebuilt: false,
            tab_order: Vec::new(),
            tab_from: None,
            scene: Scene::new(),
            pointer: None,
            mods: Modifiers::NONE,
            last_click: None,
            touch: None,
            nudge: Point::ZERO,
            pulls: false,
            gesture: None,
            turning: None,
            lost: Vec::new(),
            composing: String::new(),
            kept: None,
            offer: None,
            drag: None,
            lender: None,
            alt_tap: false,
            theme: Rc::new(Theme::light()),
            chosen_by: None,
            old_look: None,
            held: None,
            clicked: None,
            painted_in: None,
            left_panes: Vec::new(),
        }
    }
    pub fn needs_frame(&self) -> bool {
        self.core.endless || self.is_moving()
    }
    /// Whether something is on its way to where it will rest.
    pub fn is_moving(&self) -> bool {
        self.core.frame || self.core.rebuild || self.core.relayout || self.core.layout_moves
    }
    /// Ends what the user is in the middle of, such as typing a date or dragging a slider,
    /// because the window is about to close. Returns what had the focus, and whether that was
    /// visible.
    pub fn leave(&mut self, app: &mut S, now: f64) -> (Option<Id>, bool) {
        // What closes the window has often changed something before.
        self.core.now = now;
        self.catch_up(app);
        self.input(app, now, Input::WindowActive(false));
        self.catch_up(app);
        let focus = (self.core.focus, self.core.focus_visible);
        self.core.set_focus(None, false);
        self.flush(app);
        focus
    }
    /// Goes on after [`Ui::leave`], because the window stays.
    pub fn stay(&mut self, app: &mut S, now: f64, focus: (Option<Id>, bool), active: bool) {
        self.core.return_focus(focus.0, focus.1);
        self.input(app, now, Input::WindowActive(active));
    }
    /// When the next frame is due if nothing else happens.
    pub fn next_wake(&self) -> Option<f64> {
        let hold = self.touch.as_ref().and_then(|t| t.hold_at);
        self.core.timers.iter().map(|t| t.at).chain(self.core.wake_at).chain(hold).reduce(f64::min)
    }
    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.core.commands)
    }
    pub fn apply_settings(&mut self, s: Settings) {
        if self.core.settings != s {
            self.core.settings = s;
        }
        self.invalidate();
    }
    /// Rebuilds before the next frame, because the app's state may have changed.
    pub fn invalidate(&mut self) {
        self.core.rebuild = true;
    }
    /// Ends the change between light and dark at once.
    pub fn finish_look(&mut self) {
        self.old_look = None;
    }
    /// Whether the interface brings its own window frame, for finding out before there is a
    /// window.
    pub fn brings_frame(mut self, app: &S) -> bool {
        self.rebuild(app);
        self.core.framed
    }
    /// The background behind everything the app draws.
    pub fn background(&self) -> Color {
        self.theme.colors.background
    }
    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    /// Runs `f` at the time `now`, because the last frame may have been long ago.
    pub fn with_cx<R>(&mut self, now: f64, f: impl FnOnce(&mut Cx) -> R) -> R {
        self.speak();
        (self.core.now, self.core.cause) = (now, now);
        f(&mut Cx { core: &mut self.core })
    }

    // ---- frame ---------------------------------------------------------------

    /// Brings everything up to date and paints. `now` is in seconds.
    pub fn frame(&mut self, app: &mut S, now: f64) -> &Scene {
        self.speak();
        self.core.now = now;
        if let Some(due) = self.core.wake_at.take_if(|w| *w <= now) {
            // What waited for this moment begins then, however late the frame is.
            self.core.cause = self.core.cause.max(due);
        }
        self.core.relayout |= std::mem::take(&mut self.core.layout_moves);
        self.run_timers(app);
        self.long_press(app);
        self.scroll_near_edges(app);
        if std::mem::take(&mut self.pulls) && self.core.capture.is_some() {
            self.pointer_moved(app);
            self.flush(app);
        }
        // Reacting to the new layout can ask for another pass, for example when
        // something slides under the pointer. A few passes are plenty; anything
        // left over is picked up by the next frame.
        for _ in 0..4 {
            if self.core.rebuild {
                let start = Instant::now();
                self.rebuild(app);
                self.core.work.building += start.elapsed();
            }
            if !self.core.relayout {
                break;
            }
            let start = Instant::now();
            let rebuilt = self.rebuilt;
            self.layout(app);
            self.core.work.laying_out += start.elapsed();
            self.after_layout(app);
            if rebuilt {
                self.tell_lost(app);
            }
            if std::mem::take(&mut self.core.not_meant) {
                self.cancel_press(app);
            }
            self.run_edit(app);
            if std::mem::take(&mut self.core.before_paint) {
                self.run_timers(app);
            }
        }
        if let Some((id, r)) = self.core.reveal.take()
            && let Some(n) = self.find(id).map(|e| &e.node)
        {
            let r = n.to_window(r.translate(n.origin));
            let frame = std::mem::take(&mut self.core.frame);
            self.send(app, id, &Event::ScrollIntoView(r), true);
            // A pointer that rests beyond the edge while it selects gets on as well.
            self.pulls = self.core.frame && self.core.capture == Some(id);
            self.core.frame |= frame;
        }
        self.carry(app);
        let start = Instant::now();
        self.paint();
        self.core.work.painting += start.elapsed();
        // Scrolling moves content under the pointer without a new layout.
        if self.pointer.is_some() {
            let again = self.core.point_again.take().filter(|id| self.core.capture == Some(*id));
            if again.is_some() {
                self.pointer_moved(app)
            } else {
                self.update_hover(app)
            }
            self.flush(app);
        }
        self.core.text.borrow_mut().end_frame();
        &self.scene
    }

    /// Works out the language and the customs again if something they depend on has changed.
    fn choose_locale(&mut self) {
        let (settings, system) = (&self.core.settings, &self.core.system);
        if self.chosen_by.as_ref().is_none_or(|(a, b)| a != settings || b != system) {
            self.chosen_by = Some((settings.clone(), system.clone()));
            let locale = Locale::choose(settings, system);
            if *self.core.locale != locale {
                self.core.locale = Rc::new(locale);
            }
            self.speak();
        }
    }
    /// Makes the locale of this interface the one in use, as tests have several interfaces.
    fn speak(&self) {
        Locale::share(&self.core.locale);
        self.core.text.borrow_mut().set_language(&self.core.locale.fonts);
    }

    fn run_timers(&mut self, app: &mut S) {
        let now = self.core.now;
        let mut due: Vec<_> = Vec::new();
        self.core.timers.retain_mut(|t| {
            if t.at > now {
                return true;
            }
            due.push((t.at, std::mem::replace(&mut t.run, Box::new(()))));
            false
        });
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (at, run) in due {
            self.core.cause = self.core.cause.max(at);
            match run.downcast::<LocalJob<S>>() {
                Ok(f) => {
                    f(app, &mut Cx { core: &mut self.core });
                    self.core.changed = true;
                    self.core.rebuild = true;
                }
                Err(_) => log::error!("a timer was started for a type other than the app's state"),
            }
        }
    }

    fn rebuild(&mut self, app: &S) {
        self.core.rebuild = false;
        self.core.relayout = true;
        self.core.menus_changed = true;
        self.core.tabs = 0.0;
        self.core.fold.enabled = false;
        self.rebuilt = true;
        self.choose_locale();
        self.tab_order = if self.core.focus.is_some() { self.tab_order() } else { Vec::new() };
        let theme = self.core.settings.theme(&self.core.system);
        if *self.theme != theme {
            if self.theme.is_dark() != theme.is_dark() && self.root.is_some() {
                let see_through = self.core.framed && self.core.round_corners;
                let clear = if see_through { Color::TRANSPARENT } else { self.background() };
                // From where the user asked for it, or like a curtain when the system did.
                let asked = self.core.now - self.core.last_press < 0.5;
                let from = self.pointer.filter(|_| asked).unwrap_or(pt(self.core.window.w / 2.0, 0.0));
                let scene = Arc::new(std::mem::take(&mut self.scene));
                self.old_look = Some(OldLook { scene, clear, from, left: Animated::new(1.0) });
            }
            self.theme = Rc::new(theme);
        }
        (self.core.framed, self.core.grip) = (false, 0.0);
        if let Some(r) = &mut self.root {
            r.collect_states(&mut self.shared.states);
        }
        for o in &mut self.overlays {
            o.spec.content.collect_states(&mut self.shared.states);
        }
        self.shared.old_shortcuts = self.shortcuts.drain(..).map(|(_, id, s, a)| (id, s, a)).collect();
        self.core.overlay_owners = self.overlays.iter().filter(|o| !o.leaving).map(|o| o.owner).collect();
        let direction = self.core.settings.direction.unwrap_or(self.core.locale.direction());
        let cx = ViewCx {
            theme: self.theme.clone(),
            settings: self.core.settings.clone(),
            locale: self.core.locale.clone(),
            direction,
            size: self.core.window,
            maximized: self.core.maximized,
            active: self.core.window_active,
        };
        let mut root = (self.view)(app, &cx);
        let env = Env { direction, ..Env::new(self.theme.clone()) };
        root.attach_root(ROOT, &Rc::new(env), &mut self.core, &mut self.shared);
        self.take_shortcuts(None);
        self.root = Some(root);
    }

    fn take_shortcuts(&mut self, layer: Option<Id>) {
        let new = std::mem::take(&mut self.shared.shortcuts);
        if !new.is_empty() {
            // Rows come back without a rebuild when they are scrolled into view again.
            self.shortcuts.retain(|old| new.iter().all(|n| n.0 != old.1));
        }
        self.shortcuts.extend(new.into_iter().map(|(id, s, a)| (layer, id, s, a)));
    }

    fn layout(&mut self, app: &S) {
        self.core.relayout = false;
        let stirred = self.core.stirred.len();
        let win = self.core.window;
        if let Some(root) = &mut self.root {
            root.do_layout(Constraints::tight(win), app, &mut self.core, &mut self.shared);
            root.position(Point::ZERO);
        }
        self.take_shortcuts(None);
        // Without a rebuild, only elements created during layout can have declared
        // something new.
        let mut old = Vec::new();
        if std::mem::take(&mut self.rebuilt) {
            old = std::mem::take(&mut self.overlays);
        }
        self.match_overlays(&mut old);
        let mut due: Vec<_> = self.overlays.iter().filter(|o| !o.leaving).map(|o| o.id).collect();
        while !due.is_empty() {
            for id in due {
                if let Some(i) = self.overlays.iter().position(|o| o.id == id) {
                    self.layout_overlay(i, app);
                    self.take_shortcuts(Some(id));
                }
            }
            // Rows of a list in an overlay have overlays of their own.
            due = self.match_overlays(&mut old);
        }
        self.dismiss_overlays(old);
        self.shared.states.clear();
        if self.shortcuts.len() > self.many_shortcuts.max(200) {
            // Most may be of rows that were scrolled away.
            let mut there = HashSet::default();
            self.trees().for_each(|t| t.each_id(&mut |id| there.extend([id])));
            self.shortcuts.retain(|s| there.contains(&s.1));
            self.many_shortcuts = self.shortcuts.len() * 2;
        }
        self.shared.old_shortcuts.clear();
        self.note_own_edits();
        // Those that were added in the meantime are for the next layout.
        self.core.stirred.drain(..stirred);
    }

    /// Matches newly declared overlays with the ones already shown and returns them.
    fn match_overlays(&mut self, old: &mut Vec<Entry<S>>) -> Vec<Id> {
        let mut declared = Vec::new();
        let newest = old.iter().chain(&self.overlays).map(|o| o.opened).max().unwrap_or(0);
        let mut queue: std::collections::VecDeque<_> = std::mem::take(&mut self.shared.overlays).into();
        while let Some((owner, env, mut spec)) = queue.pop_front() {
            let id = owner.child(spec.key);
            declared.push(id);
            let mut prev = None;
            if let Some(i) = old.iter().position(|o| o.id == id) {
                prev = Some(old.remove(i));
            } else if let Some(i) = self.overlays.iter().position(|o| o.id == id) {
                let mut o = self.overlays.remove(i);
                o.spec.content.collect_states(&mut self.shared.states);
                prev = Some(o);
            }
            spec.content.attach_root(id, &env, &mut self.core, &mut self.shared);
            self.take_shortcuts(Some(id));
            queue.extend(std::mem::take(&mut self.shared.overlays));
            let reopened = prev.as_ref().is_some_and(|p| p.leaving);
            let fresh = prev.is_none() || reopened;
            let opened = prev.as_ref().filter(|_| !fresh).map_or(newest + 1, |p| p.opened);
            let (presence, flows, flight, restore_focus, source) = match prev {
                Some(p) => (p.presence, p.flows, p.flight, p.restore_focus, p.source),
                None => (Animated::new(0.0), None, Some(Flight::AHEAD), None, self.asked()),
            };
            self.overlays.push(Entry {
                id,
                owner,
                env,
                spec,
                presence,
                leaving: false,
                shown: 1.0,
                pivot: Point::ZERO,
                from: Rect::ZERO,
                source,
                flows,
                flight,
                restore_focus,
                fresh,
                opened,
            });
        }
        // What opened last is on top, wherever it was declared. An alert would
        // otherwise be hidden by the sheet it is about.
        let modal: Vec<_> = (0..self.overlays.len()).filter(|i| self.overlays[*i].spec.modal).collect();
        for n in (1..modal.len()).rev() {
            for w in modal[..=n].windows(2) {
                if self.overlays[w[0]].opened > self.overlays[w[1]].opened {
                    self.overlays.swap(w[0], w[1]);
                }
            }
        }
        declared
    }

    /// Overlays that are no longer declared keep their last content while they animate
    /// out.
    fn dismiss_overlays(&mut self, old: Vec<Entry<S>>) {
        // Topmost first, so that focus ends up where it was before the lowest opened.
        for mut o in old.into_iter().rev() {
            o.spec.content.restore_states(&mut self.shared.states);
            if !o.leaving {
                o.leaving = true;
                // There is nothing to return to if the button is gone as well.
                if o.presence.is_settled() {
                    o.source = o.source.and_then(|s| Some((s.0, self.rect_of(s.0)?)));
                }
                let way = self.core.window.h - o.spec.content.node.pos.y;
                let thrown = std::mem::take(&mut self.core.thrown);
                if thrown > 0.0 && way > 0.0 {
                    o.presence.set_velocity(-thrown / way);
                }
                // Unless the user or the app has moved it to something that stays.
                let stays = self.core.focus.is_some_and(|f| self.trees().any(|t| t.reaches(f)));
                if let Some(f) = o.restore_focus.take().filter(|_| !stays) {
                    self.core.return_focus(Some(f), self.core.focus_visible);
                }
            }
            // Below what is open now, since it is on its way out.
            self.overlays.insert(0, o);
        }
    }

    /// What the user has just clicked to open something.
    fn asked(&self) -> Option<(Id, Rect)> {
        let (id, r, at) = self.clicked?;
        (self.core.now - at < 0.5).then_some((id, r))
    }

    fn layout_overlay(&mut self, i: usize, app: &S) {
        let win = self.core.window;
        let anchor = self.anchor(i).unwrap_or(rect(win.w / 2.0, win.h / 2.0, 0.0, 0.0));
        let o = &mut self.overlays[i];
        // How far it is from the edge says how wide it may be, and bars do not change that.
        let mut max = overlay::available(o.spec.placement, anchor, win);
        if o.spec.above_tabs {
            max.h = (max.h - self.core.tabs).max(0.0);
        }
        let min = match o.spec.placement {
            Placement::Fill => win,
            _ if o.spec.match_width => Size::new(anchor.w.min(max.w), 0.0),
            _ => Size::ZERO,
        };
        (self.core.overlay_shown, self.core.overlay_shift) = (1.0, 0.0);
        o.spec.content.do_layout(Constraints::new(min, max), app, &mut self.core, &mut self.shared);
        o.shown = self.core.overlay_shown;
        self.place_overlay(i, anchor);
        self.overlays[i].spec.content.node.pos.y += self.core.overlay_shift;
        self.overlays[i].spec.content.position(Point::ZERO);
    }
    /// Where the owner of an overlay is, as its own words for left and right would have it.
    fn anchor(&self, i: usize) -> Option<Rect> {
        let o = &self.overlays[i];
        if let Placement::AnchoredTo { rect, .. } = o.spec.placement {
            return Some(rect);
        }
        let r = self.place_of(o.owner)?;
        Some(if o.env.direction.is_rtl() { r.mirrored(self.core.window.w) } else { r })
    }
    /// Scrolling moves what a panel belongs to without a new layout.
    fn follow_owner(&mut self, i: usize) {
        let o = &self.overlays[i];
        if !o.leaving
            && matches!(o.spec.placement, Placement::Anchored { .. })
            && let Some(anchor) = self.anchor(i)
        {
            self.place_overlay(i, anchor);
        }
    }
    fn place_overlay(&mut self, i: usize, anchor: Rect) {
        let win = self.core.window;
        let owner = self.place_of(self.overlays[i].owner);
        let o = &mut self.overlays[i];
        let placement = match o.spec.placement {
            Placement::Edge(Edge::Bottom, d) if o.spec.above_tabs => Placement::Edge(Edge::Bottom, d + self.core.tabs),
            p => p,
        };
        let mirrored = o.env.direction.is_rtl();
        let turn = |r: Rect| if mirrored { r.mirrored(win.w) } else { r };
        let (r, pivot) = overlay::place(placement, anchor, o.spec.content.node.size, win);
        o.from = match overlay::source(placement, anchor, pivot).map(turn) {
            // Such as the list of a picker, which covers it.
            _ if o.spec.match_width => owner,
            from => from,
        }
        .unwrap_or(Rect::ZERO);
        o.pivot = turn(Rect::from_origin_size(o.spec.grow_from.unwrap_or(pivot), Size::ZERO)).origin();
        o.spec.content.node.pos = turn(r).origin();
        o.spec.content.position(Point::ZERO);
    }

    /// Settles focus and hover once positions are known.
    fn after_layout(&mut self, app: &mut S) {
        let before = self.core.focus;
        if let Some(k) = self.core.focus_key.take() {
            let mut found = None;
            for el in self.trees() {
                found = found.or_else(|| find_key(el, k));
            }
            if let Some(id) = found {
                if self.is_reachable(id) {
                    self.core.set_focus(Some(id), self.core.focus_visible);
                } else if let Some(i) = self.modal() {
                    // Its turn comes when what covers it closes.
                    self.overlays[i].restore_focus = Some(id);
                }
            }
        }
        for i in 0..self.overlays.len() {
            let o = &mut self.overlays[i];
            if std::mem::take(&mut o.fresh) && o.spec.take_focus {
                let mut order = Vec::new();
                o.spec.content.focus_order(None, &mut order);
                let prev = self.core.focus;
                // Something inside may already have claimed focus.
                let inside = prev.is_some_and(|f| o.spec.content.find(f).is_some());
                if !inside {
                    o.restore_focus = o.restore_focus.or(prev);
                    self.core.set_focus(order.first().copied(), self.core.focus_visible);
                } else if before != prev {
                    o.restore_focus = o.restore_focus.or(before);
                }
            }
        }
        if let Some(f) = self.core.focus
            && !self.trees().any(|t| t.reaches(f))
        {
            // The element is gone, or something covers it. One that is gone cannot end its text
            // input by itself.
            self.core.focus_changes.push((Some(f), None));
            self.core.focus = None;
            self.core.ime_area = None;
            self.core.maximize_button = None;
            self.core.frame = true;
            // The Tab key goes on from where it was, as after deleting something with a button
            // that is part of it.
            let i = self.tab_order.iter().position(|i| *i == f).unwrap_or(0);
            let (before, after) = self.tab_order.split_at(i);
            let here = |i: &&Id| self.trees().any(|t| t.reaches(**i));
            self.tab_from = after.iter().find(here).or_else(|| before.iter().rev().find(here)).copied();
        }
        self.flush(app);
        if self.pointer.is_some() {
            self.update_hover(app);
        }
    }

    /// Remembers what to tell elements that are gone, from the outermost inwards.
    fn lose(&mut self, ids: &[Id], events: Vec<Event>) {
        let ids: Vec<Id> = ids.iter().copied().filter(|id| self.find(*id).is_none()).collect();
        if !ids.is_empty() {
            self.lost.truncate(MAX_LOST - 1);
            self.lost.insert(0, Lost { ids, events });
        }
    }
    fn tell_lost(&mut self, app: &mut S) {
        let mut lost = std::mem::take(&mut self.lost);
        let back: Vec<_> = lost.extract_if(.., |l| self.find(l.ids[0]).is_some()).collect();
        self.lost = lost;
        for Lost { ids, events } in back {
            for e in &events {
                for id in &ids {
                    if *e != Event::FocusOut || self.core.focus != Some(*id) {
                        self.send(app, *id, e, false);
                    }
                }
            }
        }
    }

    fn paint(&mut self) {
        (self.core.frame, self.core.endless) = (false, false);
        let c = &self.core;
        let circumstances = (
            (c.focus, c.focus_visible, c.capture, c.dragged, c.drop_target, c.drop_place),
            (c.window_active, c.files_over, c.pointer_is_touch, c.scale),
        );
        self.core.repaint |= self.painted_in.replace(circumstances) != Some(circumstances);
        self.scene.clear();
        for r in &mut self.core.rings {
            r.2 = false;
        }
        self.core.sides.begin_frame();
        let win = Rect::from_origin_size(Point::ZERO, self.core.window);
        // Light turns into dark softly: the new look spreads over the old one.
        if let Some(old) = &mut self.old_look {
            if self.core.animate(&mut old.left, 0.0, Spring::new(0.55, 1.0), false) {
                self.core.frame = true;
                self.scene.spread(&old.scene, old.clear, old.from, old.left.value());
            } else {
                self.old_look = None;
            }
        }
        let edits = self.core.edits;
        if self.lender.is_none() {
            self.core.edits = Edits::default();
        }
        self.core.marks.clear();
        self.core.marks.extend(self.overlays.iter().filter(|o| o.grows()).map(|o| (o.owner, 0..0)));
        if let Some(r) = &mut self.root {
            r.do_paint(Point::ZERO, &mut self.core, &mut self.scene);
        }
        let mut removed = false;
        for i in 0..self.overlays.len() {
            self.follow_owner(i);
            let (o, core, scene) = (&mut self.overlays[i], &mut self.core, &mut self.scene);
            o.flight = None;
            let target = if o.leaving { 0.0 } else { 1.0 };
            // Without motion, everything fades where it is.
            let transition = match o.spec.transition {
                Transition::None => Transition::None,
                _ if o.env.theme.reduce_motion => Transition::Fade,
                t => t,
            };
            let moving = core.animate(&mut o.presence, target, transition.spring(o.leaving), false);
            let t = o.presence.value();
            if moving {
                core.frame = true;
            } else if o.leaving {
                removed = true;
                continue;
            }
            let fade = t.clamp(0.0, 1.0);
            if o.spec.scrim > 0.0 {
                scene.fill(win, 0.0, Color::black(o.spec.scrim * fade * o.shown));
            }
            if o.grows() {
                if o.spec.transition == Transition::Zoom {
                    o.from = o.source.map_or(Rect::ZERO, |s| s.1);
                }
                grow::paint(o, core, scene, t);
                continue;
            }
            o.flows = None;
            let r = o.spec.content.node.window_rect();
            let (scale, pivot, offset, alpha) = match transition {
                Transition::Pop => (1.0, Point::ZERO, Point::ZERO, 1.0),
                Transition::Zoom => (1.12 - 0.12 * t, r.center(), Point::ZERO, (fade * 1.4).min(1.0)),
                Transition::Fade => (1.0, Point::ZERO, Point::ZERO, fade),
                Transition::None => (1.0, Point::ZERO, Point::ZERO, if o.leaving { 0.0 } else { 1.0 }),
                Transition::Slide(e) => {
                    let k = 1.0 - t;
                    let d = match if o.env.direction.is_rtl() { e.mirrored() } else { e } {
                        Edge::Top => pt(0.0, -r.bottom() * k),
                        Edge::Bottom => pt(0.0, (win.h - r.y) * k),
                        Edge::Left => pt(-r.right() * k, 0.0),
                        Edge::Right => pt((win.w - r.x) * k, 0.0),
                    };
                    (1.0, Point::ZERO, pt(core.to_pixels(d.x), core.to_pixels(d.y)), 1.0)
                }
            };
            let transformed = (scale - 1.0).abs() > 1.0e-4 || offset != Point::ZERO;
            if transformed || alpha < 1.0 || o.leaving {
                let f = Flight { scale, anchor: pivot, offset, seen: alpha, ..Flight::AHEAD };
                o.flight = Some(Flight { shape: f.drawn(r), ..f });
            }
            if transformed {
                scene.push_transform(scale, pivot, offset);
            }
            scene.push_appearance(alpha);
            o.spec.content.do_paint(Point::ZERO, core, scene);
            scene.pop_opacity();
            if transformed {
                scene.pop_transform();
            }
        }
        self.paint_drag();
        self.core.rings.retain(|r| r.2);
        self.core.sides.end_frame();
        self.core.menus_changed |= self.core.edits != edits;
        self.core.thrown = 0.0;
        self.core.repaint = false;
        if removed {
            self.overlays.retain(|o| !o.leaving || !o.presence.is_settled());
        }
    }

    // ---- lookup --------------------------------------------------------------

    fn trees(&self) -> impl Iterator<Item = &El<S>> {
        self.root.iter().chain(self.overlays.iter().filter(|o| !o.leaving).map(|o| &o.spec.content))
    }
    fn tree(&self, l: Layer) -> Option<&El<S>> {
        match l {
            Layer::Root => self.root.as_ref(),
            Layer::Overlay(i) => self.overlays.get(i).map(|o| &o.spec.content),
        }
    }
    fn find(&self, id: Id) -> Option<&El<S>> {
        self.trees().find_map(|t| t.find(id))
    }
    /// Where an element is drawn.
    fn rect_of(&self, id: Id) -> Option<Rect> {
        let r = self.place_of(id)?;
        Some(self.locate(id).map_or(r, |at| self.drawn(at.0, r)))
    }
    /// Where the layout has an element. It is drawn elsewhere while a panel is on its way.
    fn place_of(&self, id: Id) -> Option<Rect> {
        self.find(id).map(|e| e.node.window_rect())
    }
    /// How a layer is drawn, unless everything on it is where the layout has it.
    fn flight(&self, l: Layer) -> Option<Flight> {
        match l {
            Layer::Root => None,
            Layer::Overlay(i) => self.overlays.get(i)?.flight,
        }
    }
    fn drawn(&self, l: Layer, r: Rect) -> Rect {
        self.flight(l).map_or(r, |f| f.drawn(r))
    }
    fn laid_out(&self, l: Layer, p: Point) -> Point {
        self.flight(l).map_or(p, |f| f.laid_out(p))
    }
    fn locate(&self, id: Id) -> Option<(Layer, Vec<usize>)> {
        let mut path = Vec::new();
        for i in (0..self.overlays.len()).rev() {
            if !self.overlays[i].leaving && self.overlays[i].spec.content.path_to(id, &mut path) {
                return Some((Layer::Overlay(i), path));
            }
            path.clear();
        }
        self.root.as_ref()?.path_to(id, &mut path).then_some((Layer::Root, path))
    }
    /// The topmost overlay that blocks input to what is beneath it.
    fn modal(&self) -> Option<usize> {
        self.overlays.iter().rposition(|o| o.spec.modal && !o.leaving)
    }
    /// Layers that can receive input, topmost first.
    fn reachable(&self) -> Vec<Layer> {
        let bottom = self.modal();
        let mut v: Vec<_> = (bottom.unwrap_or(0)..self.overlays.len())
            .rev()
            .filter(|i| !self.overlays[*i].leaving)
            .map(Layer::Overlay)
            .collect();
        if bottom.is_none() {
            v.push(Layer::Root);
        }
        v
    }
    /// Whether input can get to an element.
    fn is_reachable(&self, id: Id) -> bool {
        self.reachable().into_iter().filter_map(|l| self.tree(l)).any(|t| t.reaches(id))
    }
    /// Everything at `p`, topmost first.
    fn hits(&self, p: Point) -> Vec<(Layer, Vec<usize>)> {
        let mut out = Vec::new();
        self.look_at(p, |l, path| {
            out.push((l, path.to_vec()));
            false
        });
        out
    }
    /// What is on top at `p`.
    fn hit(&self, p: Point) -> Option<(Layer, Vec<usize>)> {
        let mut top = None;
        self.look_at(p, |l, path| {
            top = Some((l, path.to_vec()));
            true
        });
        top
    }
    /// Goes through what is drawn at `p`, topmost first, until `found` returns `true`.
    fn look_at(&self, p: Point, mut found: impl FnMut(Layer, &[usize]) -> bool) {
        for l in self.reachable() {
            let mut at = p;
            if let Some(f) = self.flight(l) {
                if !f.shape.contains(p) {
                    continue;
                }
                // It is in the way of what is beneath, but nobody can tell yet what is on it.
                if !f.is_clear() {
                    if self.tree(l).is_some_and(|t| t.can_be_hit(self.core.pointer_is_touch)) {
                        return;
                    }
                    continue;
                }
                at = f.laid_out(p);
            }
            let touch = self.core.pointer_is_touch;
            if self.tree(l).is_some_and(|t| t.hits(at, touch, &mut Vec::new(), &mut |path| found(l, path))) {
                return;
            }
        }
    }
    /// Whether a panel is in the way at `p` that cannot be pressed: it has only begun to
    /// appear, or is on its way out and still hides what is beneath.
    fn is_covered(&self, p: Point) -> bool {
        let touch = self.core.pointer_is_touch;
        let comes = |o: &Entry<S>| {
            let unclear = o.flight.is_some_and(|f| !f.is_clear() && f.shape.contains(p));
            !o.leaving && unclear && o.spec.content.can_be_hit(touch)
        };
        let goes = |o: &Entry<S>| {
            let at = o.flight.map_or(Some(p), |f| (f.is_clear() && f.shape.contains(p)).then(|| f.laid_out(p)));
            // What it belongs to can be pressed again at once.
            let own = o.from.contains(p);
            o.leaving && !own && at.is_some_and(|p| o.spec.content.hits(p, touch, &mut Vec::new(), &mut |_| true))
        };
        match self.hit(p) {
            Some((Layer::Overlay(_), _)) => false,
            Some((Layer::Root, path)) if self.root.as_ref().is_some_and(|r| r.is_covered(&path, p)) => true,
            _ => self.overlays.iter().any(|o| comes(o) || goes(o)),
        }
    }

    // ---- for tests -----------------------------------------------------------

    /// Why a click at `p` would not reach the element there yet, if it is a matter of time.
    pub fn obstacle(&self, id: accesskit::NodeId, p: Point) -> Option<&'static str> {
        let layer = |id: accesskit::NodeId| self.locate(Id(id.0 as _)).map(|at| at.0);
        // It may be a part of an element, such as the month in a date.
        let on = layer(id).or_else(|| layer(self.part(id)?.0));
        if on.is_some_and(|l| self.flight(l).is_some()) {
            Some("the panel it is on is still opening")
        } else if self.is_covered(p) {
            Some("a panel that is closing is still in front of it")
        } else {
            None
        }
    }

    pub fn view(&self) -> ViewFn<S> {
        self.view.clone()
    }
    /// What only the user decides: how far everything is scrolled, where columns are,
    /// how far rows are swiped and how tall sheets are. Also of what is beneath a sheet.
    pub fn offsets(&self) -> Vec<Point> {
        use accesskit::Role;
        let (mut nodes, mut top) = (Vec::new(), Vec::new());
        self.trees().for_each(|t| access_nodes(t, &self.core, &mut nodes, &mut top));
        let at = |v: Option<f64>| v.unwrap_or(0.0) as f32;
        let place = |(_, n): &(accesskit::NodeId, accesskit::Node)| match (n.role(), n.bounds()) {
            (Role::ListItem | Role::ColumnHeader, Some(b)) => Some(pt(b.x0 as f32, b.width() as f32)),
            (Role::Dialog, Some(b)) => Some(pt(b.y0 as f32, b.height() as f32)),
            _ if n.scroll_x().or(n.scroll_y()).is_some() => Some(pt(at(n.scroll_x()), at(n.scroll_y()))),
            _ => None,
        };
        nodes.iter().filter_map(place).collect()
    }
    pub fn open_overlays(&self) -> usize {
        self.overlays.iter().filter(|o| !o.leaving && o.spec.dismissable).count()
    }
    pub fn is_held(&self) -> bool {
        self.core.capture.is_some()
            || self.touch.is_some()
            || self.carries()
            || self.gesture.as_ref().is_some_and(|g| g.left.is_none())
    }
    /// What must never be true after a frame.
    pub fn faults(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(f) = self.core.focus
            && !self.is_reachable(f)
        {
            let there = self.find(f).map(|e| (e.node.window_rect(), e.node.env.disabled));
            out.push(format!("the focus is where the keyboard cannot reach: {there:?}"));
        }
        out
    }

    // ---- input ---------------------------------------------------------------

    fn dispatch(&mut self, app: &mut S, at: &(Layer, Vec<usize>), e: &Event, bubble: bool) -> bool {
        // Elements may share state, except while the pointer or the content only moves.
        let moves = matches!(e, Event::PointerMove(_) | Event::PointerEnter | Event::PointerLeave | Event::Wheel(_));
        self.core.repaint |= !moves || self.core.capture.is_some();
        let mut stopped = false;
        let there = match at.0 {
            Layer::Overlay(i) => self.overlays.get(i).and_then(|o| self.held_in(o.id).or(o.flight)),
            Layer::Root => None,
        };
        let moved = there.map(|f| e.moved(|p| f.laid_out(p)));
        let e = moved.as_ref().unwrap_or(e);
        let tree = match at.0 {
            Layer::Root => self.root.as_mut(),
            Layer::Overlay(i) => self.overlays.get_mut(i).map(|o| &mut o.spec.content),
        };
        if let Some(t) = tree {
            t.dispatch(&at.1, e, bubble, app, &mut self.core, &mut stopped);
        }
        stopped
    }
    /// How a panel was drawn when it was pressed, as long as the pointer has stayed there. What
    /// was pressed may since have moved on beneath it.
    fn held_in(&self, panel: Id) -> Option<Flight> {
        let (id, at, f) = self.held?;
        (id == panel && self.pointer.is_some_and(|p| p.distance(at) < 9.0)).then_some(f)
    }
    fn send(&mut self, app: &mut S, id: Id, e: &Event, bubble: bool) -> bool {
        match (self.locate(id), e) {
            (Some(at), _) => return self.dispatch(app, &at, e, bubble),
            (None, Event::PointerUp(_) | Event::PointerCancel) => self.lose(&[id], vec![Event::PointerCancel]),
            (None, Event::FocusOut) => self.lose(&[id], vec![Event::FocusOut]),
            _ => {}
        }
        false
    }

    /// Delivers the follow-ups of an event: focus changes and overlay dismissals.
    fn flush(&mut self, app: &mut S) {
        for _ in 0..8 {
            let changes = std::mem::take(&mut self.core.focus_changes);
            let dismiss = self.core.dismiss.take();
            if changes.is_empty() && dismiss.is_none() {
                break;
            }
            for (old, new) in changes {
                let back = self.lend(app, old, new);
                if let Some(n) = new.filter(|n| self.core.focus == Some(*n)) {
                    if !back {
                        self.send(app, n, &Event::FocusIn, false);
                    }
                    if let Some(r) = self.place_of(n) {
                        self.send(app, n, &Event::ScrollIntoView(r), true);
                    }
                }
            }
            if let Some((mut id, chain)) = dismiss {
                while let Some((Layer::Overlay(i), _)) = self.locate(id) {
                    let (owner, key, menu) = {
                        let o = &self.overlays[i];
                        (o.owner, o.spec.key, o.spec.menu)
                    };
                    self.send(app, owner, &Event::OverlayDismissed(key), false);
                    if !(chain && menu) {
                        break;
                    }
                    // Continue only while the owner is itself part of a menu.
                    match self.locate(owner) {
                        Some((Layer::Overlay(j), _)) if self.overlays[j].spec.menu => id = owner,
                        _ => break,
                    }
                }
            }
        }
        self.core.focus_back = None;
    }

    /// Shows the result of earlier input, whose callbacks may have changed the app's state.
    /// Elements made for the old state could act on rows that no longer exist.
    fn catch_up(&mut self, app: &mut S) {
        for _ in 0..4 {
            if !self.core.rebuild {
                break;
            }
            // Lists place their rows while painting, so nothing less than a frame will do.
            self.frame(app, self.core.now);
            // It still has to reach the screen.
            self.core.frame = true;
        }
    }

    pub fn input(&mut self, app: &mut S, now: f64, input: Input) {
        self.speak();
        (self.core.now, self.core.cause) = (now, now);
        // Movement comes too often for this, and rarely does more than give feedback.
        let acts = match &input {
            Input::PointerButton { .. }
            | Input::Key { .. }
            | Input::Ime(_)
            | Input::FilesDropped(_)
            | Input::Access(_) => true,
            Input::Touch { phase, .. } => *phase != TouchPhase::Move,
            // Lifting the fingers may carry out what a row was swiped to.
            Input::Wheel { phase, .. } => *phase == WheelPhase::Ended,
            _ => false,
        };
        if acts {
            self.catch_up(app);
        }
        match input {
            Input::PointerMoved(p) => {
                self.pointer = Some(p);
                self.core.pointer_is_touch = false;
                self.pointer_moved(app);
            }
            Input::PointerLeft => {
                if self.core.capture.is_none() && !self.carries() {
                    self.pointer = None;
                    self.update_hover(app);
                }
            }
            Input::PointerButton { button, pressed } => self.pointer_button(app, button, pressed),
            Input::Wheel { delta, precise, phase } => {
                // The pointer may leave the window in the middle of a gesture.
                if let Some(pos) = self.pointer.or(self.gesture.as_ref().map(|g| g.pos)) {
                    self.wheel(app, WheelEvent { pos, delta, precise, phase, mods: self.mods });
                }
            }
            Input::Pinch(k) => {
                if let Some(p) = self.pointer {
                    self.pinch(app, p, k);
                }
            }
            Input::Touch { id, phase, pos } => self.touch(app, id, phase, pos),
            Input::Modifiers(m) => self.mods = m,
            Input::Key { event, pressed } => self.key(app, event, pressed),
            Input::Ime(e) => self.ime(app, e),
            Input::WindowActive(a) => {
                self.kept = None;
                if !a && !self.composing.is_empty() {
                    let text = std::mem::take(&mut self.composing);
                    self.ime(app, ImeEvent::Commit(text.clone()));
                    self.kept = Some(text);
                }
                self.core.window_active = a;
                self.core.rebuild = true;
                if !a {
                    self.alt_tap = false;
                    self.cancel_press(app);
                    self.let_go(app, false);
                }
            }
            Input::Maximized(m) => {
                if self.core.maximized != m {
                    self.core.maximized = m;
                    self.core.rebuild = true;
                }
            }
            Input::Resized { size, scale } => {
                if self.core.window != size || self.core.scale != scale {
                    self.core.window = size;
                    self.core.scale = scale;
                    self.core.rebuild = true;
                }
            }
            Input::System(s) => {
                self.core.system = s;
                self.core.rebuild = true;
            }
            Input::FilesHovered(f) => {
                (self.core.files_over, self.core.frame) = (!f.is_empty(), true);
                let at = self.hits(self.pointer.unwrap_or(pt(self.core.window.w / 2.0, self.core.window.h / 2.0)));
                if let Some(at) = at.first() {
                    self.dispatch(app, at, &Event::FilesHovered(f), true);
                }
            }
            Input::FilesDropped(f) => {
                (self.core.files_over, self.core.frame) = (false, true);
                let p = self.pointer.unwrap_or(pt(self.core.window.w / 2.0, self.core.window.h / 2.0));
                let e = Event::FilesDropped(p, f);
                if !self.hits(p).iter().any(|at| self.dispatch(app, at, &e, true)) {
                    // Systems do not tell where the pointer is while something is dragged over
                    // the window, so a place that takes files may be elsewhere.
                    let mut ids = Vec::new();
                    self.reachable().into_iter().filter_map(|l| self.tree(l)).for_each(|t| t.ids(&mut ids));
                    ids.into_iter().any(|id| self.send(app, id, &e, false));
                }
            }
            Input::Access(r) => self.access_action(app, r),
        }
        self.flush(app);
        if self.core.ime_restart {
            // Whoever was composing has kept it already.
            self.composing.clear();
        }
    }

    fn ime(&mut self, app: &mut S, e: ImeEvent) {
        match &e {
            ImeEvent::Preedit(t, _) => self.composing.clone_from(t),
            ImeEvent::Commit(t) if self.kept.take().is_some_and(|k| k == *t) => return,
            ImeEvent::Commit(_) => self.composing.clear(),
        }
        if let Some(f) = self.core.focus {
            self.send(app, f, &Event::Ime(e), true);
        }
    }

    fn pointer_event(&self, button: PointerButton, clicks: u32) -> PointerEvent {
        PointerEvent {
            pos: self.pointer.unwrap_or_default(),
            button,
            clicks,
            mods: self.mods,
            touch: self.core.pointer_is_touch,
        }
    }

    fn pointer_moved(&mut self, app: &mut S) {
        if self.carries() {
            self.core.frame = true;
            return self.carry(app);
        }
        self.update_hover(app);
        let e = Event::PointerMove(self.pointer_event(PointerButton::Primary, 0));
        if let Some(c) = self.core.capture {
            self.send(app, c, &e, false);
        } else if let Some(at) = self.pointer.and_then(|p| self.hit(p)) {
            self.dispatch(app, &at, &e, true);
        }
        self.pull(app);
    }

    fn update_hover(&mut self, app: &mut S) {
        let hit = match self.pointer {
            _ if self.carries() => None,
            Some(p) if !(self.core.pointer_is_touch && self.touch.is_none()) => self.hit(p),
            _ => None,
        };
        let mut ids = Vec::new();
        let mut cursor = None;
        if let Some((l, path)) = &hit
            && let Some(mut el) = self.tree(*l)
        {
            ids.push(el.node.id);
            cursor = el.w.cursor();
            for i in path {
                el = &el.children[*i];
                ids.push(el.node.id);
                if !el.node.env.disabled {
                    cursor = el.w.cursor().or(cursor);
                }
            }
        }
        if let Some(c) = self.core.capture {
            cursor = self.find(c).and_then(|e| e.w.cursor());
        }
        self.core.cursor = if self.carries() { Cursor::Grabbing } else { cursor.unwrap_or_default() };
        if ids != self.core.hover {
            let old = std::mem::replace(&mut self.core.hover, ids.clone());
            for id in old.iter().filter(|i| !ids.contains(i)) {
                self.send(app, *id, &Event::PointerLeave, false);
            }
            for id in ids.iter().filter(|i| !old.contains(i)) {
                self.send(app, *id, &Event::PointerEnter, false);
            }
            self.core.frame = true;
        }
    }

    fn pointer_button(&mut self, app: &mut S, button: PointerButton, pressed: bool) {
        let Some(p) = self.pointer else { return };
        if self.carries() {
            if button == PointerButton::Primary {
                // A second press means that the release never came.
                self.let_go(app, !pressed);
            }
            return;
        }
        if !pressed {
            self.offer = None;
            let clicks = self.last_click.map_or(1, |c| c.3);
            let e = Event::PointerUp(self.pointer_event(button, clicks));
            match self.core.capture {
                Some(_) if button != self.core.capture_button => return,
                Some(c) => {
                    self.clicked = self.rect_of(c).map(|r| (c, r, self.core.now));
                    self.send(app, c, &e, false);
                    self.core.capture = None;
                    self.core.capture_locked = false;
                    self.core.frame = true;
                    self.pass_click(app);
                }
                None => {
                    if let Some(at) = self.hit(p) {
                        self.dispatch(app, &at, &e, true);
                    }
                }
            }
            self.held = None;
            self.update_hover(app);
            return;
        }
        // A second button must not start another press.
        if self.core.capture.is_some() || self.is_covered(p) {
            return;
        }
        let now = self.core.now;
        let clicks = match self.last_click {
            // A slow frame in between does not make the hand slower.
            Some((t, q, b, n))
                if now - self.core.waited - t < self.core.double_click && q.distance(p) < 6.0 && b == button =>
            {
                n + 1
            }
            _ => 1,
        };
        self.last_click = Some((now, p, button, clicks));
        self.core.capture_button = button;
        self.core.last_press = now;
        self.alt_tap = false;
        let hit = self.hit(p);
        if self.dismiss_outside(app, hit.as_ref().map(|h| h.0)) {
            return;
        }
        if self.coasting_at(p).is_some() {
            // A click is meant for what can be seen, so that has to stay where it is.
            let e = WheelEvent { pos: p, precise: true, phase: WheelPhase::Ended, ..Default::default() };
            self.cancel_gesture(app, e);
            self.begin(app, p);
            self.lift(app, e);
            self.gesture = None;
        }
        self.core.focus_visible = false;
        self.core.frame = true;
        self.core.soft_press = false;
        self.held = hit.as_ref().and_then(|(l, _)| match l {
            Layer::Overlay(i) => self.overlays[*i].flight.map(|f| (self.overlays[*i].id, p, f)),
            Layer::Root => None,
        });
        let e = Event::PointerDown(self.pointer_event(button, clicks));
        let handled = hit.is_some_and(|at| self.dispatch(app, &at, &e, true));
        if button == PointerButton::Primary {
            self.offer_drag(p);
        }
        let background = !handled && button == PointerButton::Primary;
        if background && self.core.focus.is_some() && self.modal().is_none() {
            self.core.set_focus(None, false);
        }
    }

    /// Repeats a click for the elements around the one that did not want it.
    fn pass_click(&mut self, app: &mut S) {
        let Some((id, p)) = self.core.passed.take() else { return };
        let Some((layer, mut path)) = self.locate(id) else { return };
        if path.pop().is_some() {
            self.dispatch(app, &(layer, path), &Event::PointerDown(p), true);
            if let Some(c) = self.core.capture.take() {
                self.send(app, c, &Event::PointerUp(p), false);
            }
            self.core.capture_locked = false;
        }
    }

    /// Closes overlays above the one that was clicked. Returns whether the click was
    /// used up by doing so.
    fn dismiss_outside(&mut self, app: &mut S, hit: Option<Layer>) -> bool {
        let mut swallowed = false;
        for i in (0..self.overlays.len()).rev() {
            if hit == Some(Layer::Overlay(i)) {
                break;
            }
            let o = &self.overlays[i];
            if o.leaving {
                continue;
            }
            // Closing a menu takes its parent menus along, but not a sheet beneath.
            if swallowed && !o.spec.menu {
                break;
            }
            // Clicks on plain content inside the overlay are not outside clicks.
            let on = |p| o.spec.content.node.window_rect().contains(p) || o.flight.is_some_and(|f| f.shape.contains(p));
            let inside = self.pointer.is_some_and(on);
            if inside {
                break;
            }
            let modal = o.spec.modal;
            if o.spec.dismissable {
                let (owner, key) = (o.owner, o.spec.key);
                self.send(app, owner, &Event::OverlayDismissed(key), false);
            }
            if modal {
                swallowed = true;
                if !self.overlays[i].spec.menu {
                    break;
                }
            }
        }
        swallowed
    }

    fn cancel_press(&mut self, app: &mut S) {
        self.offer = None;
        if let Some(c) = self.core.capture.take() {
            self.send(app, c, &Event::PointerCancel, false);
        }
        self.held = None;
        self.core.capture_locked = false;
        self.core.frame = true;
    }

    fn wheel(&mut self, app: &mut S, e: WheelEvent) {
        let now = self.core.now;
        let left = self.gesture.as_ref().and_then(|g| g.left);
        // Momentum begins when the fingers have just left. No hand is that quick.
        let coasts = left.is_some_and(|t| e.phase != WheelPhase::Began || e.delta != Point::ZERO && now - t < 0.07);
        if !e.precise {
            // On macOS, Control and the wheel enlarge the whole screen.
            let zooms = e.mods.ctrl && !cfg!(target_os = "macos");
            if !(zooms && self.pinch(app, e.pos, zoom(e.delta.y / NOTCH))) {
                self.notch(app, e);
            }
        } else if coasts {
            let phase = if e.phase == WheelPhase::Began { WheelPhase::Moved } else { e.phase };
            self.scroll(app, WheelEvent { phase, ..e });
            if phase == WheelPhase::Ended {
                self.gesture = None;
            }
        } else if e.phase == WheelPhase::Began
            && !self.gesture.as_ref().is_some_and(|g| g.left.is_none() && g.unaimed == Some(Point::ZERO))
        {
            // With a finger on the screen and two on the trackpad.
            self.cancel_gesture(app, e);
            self.begin(app, e.pos);
            self.follow(app, e);
        } else {
            self.follow(app, e);
        }
        self.update_hover(app);
    }
    /// Returns whether something could be enlarged.
    fn pinch(&mut self, app: &mut S, p: Point, k: f32) -> bool {
        self.hits(p).iter().any(|at| self.dispatch(app, at, &Event::Pinch(p, k), true))
    }
    /// Starts a gesture whose direction is not known yet.
    fn begin(&mut self, app: &mut S, pos: Point) {
        let over = self.hits(pos).iter().map(|at| self.ids_along(at)).collect();
        let caught = self.coasting_at(pos);
        self.gesture = Some(Gesture { over, pos, unaimed: Some(Point::ZERO), caught, left: None });
        let e = WheelEvent { pos, precise: true, phase: WheelPhase::Began, ..Default::default() };
        match caught {
            Some(id) => self.send(app, id, &Event::Wheel(e), false),
            None => self.scroll(app, e),
        };
    }
    /// Lets go of what the fingers caught.
    fn uncatch(&mut self, app: &mut S, e: WheelEvent) -> bool {
        let caught = self.gesture.as_mut().and_then(|g| g.caught.take());
        let e = WheelEvent { phase: WheelPhase::Ended, ..e };
        caught.is_some_and(|id| self.send(app, id, &Event::Wheel(e), false))
    }
    /// Lets areas tell whether they scroll in the direction of `way`.
    fn aim(&mut self, app: &mut S, e: WheelEvent, way: Point) {
        if let Some(g) = &mut self.gesture {
            g.unaimed = None;
        }
        self.uncatch(app, WheelEvent { delta: Point::ZERO, ..e });
        let e = WheelEvent { delta: way, phase: WheelPhase::Began, ..e };
        if let (Some(id), Some(g)) = (self.core.grows, &mut self.gesture)
            && way.y < -way.x.abs()
            && let Some(n) = g.over.first().and_then(|ids| ids.iter().position(|i| *i == id))
        {
            g.over.truncate(1);
            g.over[0].truncate(n + 1);
        }
        if !self.scroll(app, e) {
            // Nothing goes any further that way. The first area may show that.
            self.scroll(app, WheelEvent { delta: Point::ZERO, ..e });
        }
    }
    /// The fingers of a gesture move or leave.
    fn follow(&mut self, app: &mut S, mut e: WheelEvent) {
        let ends = e.phase == WheelPhase::Ended;
        if let Some(way) = self.gesture.as_mut().and_then(|g| g.unaimed.as_mut()) {
            if !ends {
                *way += e.delta;
            }
            let way = *way;
            if !is_aimed(way) && !(ends && way != Point::ZERO) {
                if ends {
                    self.lift(app, e);
                }
                return;
            }
            self.aim(app, e, way);
            if ends {
                self.scroll(app, WheelEvent { delta: way, phase: WheelPhase::Moved, ..e });
            } else {
                e.delta = way;
            }
        }
        if ends {
            self.lift(app, e);
        } else if e.delta != Point::ZERO {
            self.scroll(app, WheelEvent { phase: WheelPhase::Moved, ..e });
        }
    }
    fn lift(&mut self, app: &mut S, e: WheelEvent) {
        for ids in self.gesture.iter().flat_map(|g| g.over.clone()).collect::<Vec<_>>() {
            let end = Event::Wheel(WheelEvent { delta: Point::ZERO, ..e });
            self.lose(&ids, vec![Event::PointerCancel, end]);
        }
        if !self.uncatch(app, e) {
            self.scroll(app, e);
        }
        if let Some(g) = &mut self.gesture {
            g.left = Some(self.core.now);
        }
    }

    /// Turns a wheel by a notch or a part of one.
    fn notch(&mut self, app: &mut S, e: WheelEvent) {
        let now = self.core.now;
        let sideways = e.delta.x.abs() > e.delta.y.abs() || e.mods.shift;
        let goes_on = |t: &Turning| now - t.at < WHEEL_RESTS && t.sideways == sideways && t.pos.distance(e.pos) < 12.0;
        if let Some(t) = self.turning.as_mut().filter(|t| goes_on(t)) {
            t.at = now;
            let id = t.id;
            if self.locate(id).is_some() {
                self.send(app, id, &Event::Wheel(e), false);
                return;
            }
        }
        let used = self.scroll(app, e);
        let by = self.core.stopped_by.filter(|_| used);
        self.turning = by.map(|id| Turning { id, pos: e.pos, sideways, at: now });
    }

    /// Ends a gesture that the user did not finish.
    fn cancel_gesture(&mut self, app: &mut S, e: WheelEvent) {
        let Some(g) = self.gesture.as_ref().filter(|g| g.left.is_none()) else { return };
        let e = WheelEvent { pos: g.pos, delta: Point::ZERO, phase: WheelPhase::Ended, ..e };
        for at in self.gesture_over() {
            self.dispatch(app, &at, &Event::PointerCancel, true);
        }
        self.lift(app, e);
        self.gesture = None;
    }

    /// What still moves at `p` after an earlier gesture.
    fn coasting_at(&self, p: Point) -> Option<Id> {
        let (layer, path) = self.hits(p).into_iter().next()?;
        let mut el = self.tree(layer);
        let along = std::iter::once(el).chain(path.iter().map(|i| {
            el = el.and_then(|e| e.children.get(*i));
            el
        }));
        along.flatten().filter(|e| e.w.is_coasting()).last().map(|e| e.node.id)
    }

    /// The elements where the gesture began, topmost first.
    fn gesture_over(&self) -> Vec<(Layer, Vec<usize>)> {
        // Rows may have been recycled since, but not the list they were in.
        let last = |ids: &Vec<Id>| ids.iter().rev().find_map(|id| self.locate(*id));
        self.gesture.iter().flat_map(|g| &g.over).filter_map(last).collect()
    }
    /// Returns whether something used the event.
    fn scroll(&mut self, app: &mut S, e: WheelEvent) -> bool {
        let over = if e.precise { self.gesture_over() } else { Vec::new() };
        // Bars floating over a list let the list scroll.
        let over = if over.is_empty() { self.hits(e.pos) } else { over };
        over.iter().any(|at| self.dispatch(app, at, &Event::Wheel(e), true))
    }
    fn ids_along(&self, (layer, path): &(Layer, Vec<usize>)) -> Vec<Id> {
        let mut ids = Vec::new();
        let mut el = self.tree(*layer);
        for i in path {
            ids.extend(el.map(|e| e.node.id));
            el = el.and_then(|e| e.children.get(*i));
        }
        ids.extend(el.map(|e| e.node.id));
        ids
    }

    /// A place in the small control that a finger just missed. Everything that can be pressed
    /// is as large as a fingertip that way, whatever it looks like.
    fn meant(&self, p: Point) -> Option<Point> {
        let at = self.hit(p);
        let (layer, path) = match &at {
            Some((layer, path)) => (*layer, &path[..]),
            // Beside what is open, a tap closes it.
            None if self.overlays.is_empty() => (Layer::Root, &[][..]),
            None => return None,
        };
        let tree = self.tree(layer)?;
        if at.is_some() && path.iter().try_fold(tree, |el, i| el.children.get(*i)).is_none_or(|el| el.w.focusable()) {
            return None;
        }
        let mut controls = Vec::new();
        tree.focus_order(None, &mut controls);
        // A tap beside the text that is being edited ends that.
        controls.retain(|id| self.core.ime_area.is_none() || self.core.focus != Some(*id));
        let near = controls.into_iter().filter_map(|id| {
            let mut to = Vec::new();
            // What lies behind the finger must not get in the way.
            let el = tree.path_to(id, &mut to).then(|| to.iter().fold(tree, |el, i| &el.children[*i]))?;
            let r = self.drawn(layer, el.node.window_rect());
            let room = |size: f32| ((FINGER - size) / 2.0).max(0.0);
            if r.w < 1.0 || r.h < 1.0 || !to.starts_with(path) || !r.expand_xy(room(r.w), room(r.h)).contains(p) {
                return None;
            }
            let inner = pt(p.x.clamp(r.x + 0.5, r.right() - 0.5), p.y.clamp(r.y + 0.5, r.bottom() - 0.5));
            let reached = self.hit(inner).is_some_and(|(l, hit)| l == layer && hit.starts_with(&to));
            reached.then_some((inner, inner.distance(p)))
        });
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0)
    }

    fn touch(&mut self, app: &mut S, id: u64, phase: TouchPhase, pos: Point) {
        if self.touch.as_ref().is_some_and(|t| t.id != id) {
            return;
        }
        let now = self.core.now;
        self.core.pointer_is_touch = true;
        if phase == TouchPhase::Down {
            self.nudge = self.meant(pos).map_or(Point::ZERO, |to| to - pos);
        }
        let pos = pos + self.nudge;
        self.pointer = Some(pos);
        if self.carries() {
            match phase {
                TouchPhase::Down => {}
                TouchPhase::Move => self.pointer_moved(app),
                TouchPhase::Up | TouchPhase::Cancel => {
                    self.touch = None;
                    self.let_go(app, phase == TouchPhase::Up);
                    self.pointer = None;
                    self.update_hover(app);
                }
            }
            return;
        }
        let wheel = |delta, phase, mods| WheelEvent { pos, delta, precise: true, phase, mods };
        match phase {
            TouchPhase::Down => {
                // A finger catches what moves, without pressing what happens to be there.
                let caught = self.coasting_at(pos).is_some();
                self.touch = Some(TouchState {
                    id,
                    start: pos,
                    last: pos,
                    trace: Trace::new(pos, now),
                    panning: caught,
                    hold_at: (!caught).then_some(now + LONG_PRESS),
                    button: PointerButton::Primary,
                });
                self.update_hover(app);
                if caught {
                    let layer = self.hits(pos).first().map(|h| h.0);
                    self.dismiss_outside(app, layer);
                    self.wheel(app, wheel(Point::ZERO, WheelPhase::Began, self.mods));
                } else {
                    self.pointer_button(app, PointerButton::Primary, true);
                }
            }
            TouchPhase::Move => {
                let Some(t) = &mut self.touch else { return };
                let (delta, way) = (pos - t.last, pos - t.start);
                t.last = pos;
                t.trace.add(pos, now);
                let far = t.start.distance(pos) > 9.0;
                if far {
                    t.hold_at = None;
                }
                if !t.panning {
                    // A long press has already been answered.
                    let held = t.button == PointerButton::Secondary;
                    // The pressed widget sees every movement first and may claim it, even
                    // if the finger went far at once.
                    self.pointer_moved(app);
                    if !far || held || self.core.capture_locked || self.carries() {
                        return;
                    }
                    self.cancel_press(app);
                    self.wheel(app, wheel(Point::ZERO, WheelPhase::Began, self.mods));
                    self.aim(app, wheel(way, WheelPhase::Began, self.mods), way);
                }
                if let Some(t) = &mut self.touch {
                    t.panning = true;
                }
                self.wheel(app, wheel(delta, WheelPhase::Moved, self.mods));
            }
            TouchPhase::Up | TouchPhase::Cancel => {
                let Some(t) = self.touch.take() else { return };
                if t.panning && phase == TouchPhase::Cancel {
                    self.cancel_gesture(app, wheel(Point::ZERO, WheelPhase::Ended, self.mods));
                } else if t.panning {
                    // A finger that rested before lifting does not fling.
                    let v = t.trace.velocity(now);
                    self.wheel(app, wheel(v, WheelPhase::Ended, self.mods));
                    self.gesture = None;
                } else if phase == TouchPhase::Up {
                    self.pointer_button(app, t.button, false);
                } else {
                    self.cancel_press(app);
                }
                // Fingers do not hover.
                self.pointer = None;
                self.update_hover(app);
            }
        }
    }

    /// Turns a finger that rests on the screen into a secondary press, if there is
    /// something that reacts to one.
    fn long_press(&mut self, app: &mut S) {
        let now = self.core.now;
        if self.touch.as_mut().and_then(|t| t.hold_at.take_if(|at| *at <= now)).is_none() || self.core.capture_locked {
            return;
        }
        if self.pick_up(app) {
            return;
        }
        self.catch_up(app);
        let Some(at) = self.pointer.and_then(|p| self.hit(p)) else { return };
        let press = self.core.capture.take();
        let rebuild = std::mem::take(&mut self.core.rebuild);
        let e = Event::PointerDown(self.pointer_event(PointerButton::Secondary, 1));
        self.dispatch(app, &at, &e, true);
        // Glass stops every press without doing anything with it, so look at the effect.
        let used = self.core.rebuild;
        self.core.rebuild |= rebuild;
        if used {
            if let Some(t) = &mut self.touch {
                t.button = PointerButton::Secondary;
            }
            self.core.capture_button = PointerButton::Secondary;
            if let Some(c) = press {
                self.send(app, c, &Event::PointerCancel, false);
            }
        } else {
            self.core.capture = press;
        }
        self.flush(app);
    }

    fn key(&mut self, app: &mut S, e: KeyEvent, pressed: bool) {
        if pressed && self.carries() && e.is(NamedKey::Escape) {
            return self.let_go(app, false);
        }
        let alt = e.is(NamedKey::Alt);
        if pressed {
            self.alt_tap = alt;
            (self.core.key_taken, self.core.leaves_search) = (false, false);
            self.core.last_press = self.core.now;
            self.core.frame = true;
            let focus = self.core.focus.filter(|_| e.is_activation());
            self.clicked = focus.and_then(|f| Some((f, self.rect_of(f)?, self.core.now)));
        }
        let target =
            self.core.focus.and_then(|f| self.locate(f)).or_else(|| self.reachable().first().map(|l| (*l, Vec::new())));
        if !pressed {
            if let Some(at) = target {
                self.dispatch(app, &at, &Event::KeyUp(e.clone()), true);
            }
            // Alt is part of many combinations, so on its own it counts when released.
            if alt && std::mem::take(&mut self.alt_tap) {
                self.run_shortcut(app, &KeyEvent { mods: Modifiers::NONE, ..e });
            }
            return;
        }
        if let Some(at) = target
            && self.dispatch(app, &at, &Event::KeyDown(e.clone()), true)
        {
            return;
        }
        if e.is(NamedKey::Tab) && !e.mods.ctrl && !e.mods.alt && !e.mods.meta {
            self.move_focus(e.mods.shift);
            return;
        }
        if e.is(NamedKey::Escape) {
            let within = &self.overlays[self.modal().unwrap_or(0)..];
            let top = within.iter().rev().find(|o| !o.leaving && o.spec.dismissable);
            if let Some((owner, key)) = top.map(|o| (o.owner, o.spec.key)) {
                self.send(app, owner, &Event::OverlayDismissed(key), false);
                return;
            }
        }
        if alt || self.run_shortcut(app, &e) {
            return;
        }
        if e.is(NamedKey::F6) && !e.mods.ctrl && !e.mods.alt && !e.mods.meta {
            return self.next_pane(e.mods.shift);
        }
        if self.core.leaves_search && self.enter_list(app, &e) {
            return;
        }
        // A sheet has to be answered first.
        let command = window_command(&e).filter(|c| *c != Command::CloseWindow || self.modal().is_none());
        if cfg!(target_os = "macos") && command.is_some() {
            self.core.commands.extend(command);
        } else if !self.core.key_taken
            && !self.scroll_by_key(app, &e)
            && self.core.focus.is_none()
            && (e.is(NamedKey::ArrowDown) || e.is(NamedKey::ArrowUp))
        {
            // Such as in a window that has just opened.
            self.enter_list(app, &e);
        }
    }

    /// Uses a key in the first list after what has the focus, such as a search field.
    fn enter_list(&mut self, app: &mut S, e: &KeyEvent) -> bool {
        let order = self.tab_order();
        let from = order.iter().position(|id| self.core.focus == Some(*id)).map_or(0, |i| i + 1);
        // Without a place to go on from, the one in the middle is more likely meant than others.
        let middles = if from == 0 { self.middles() } else { Vec::new() };
        let is_list = |id: &Id| self.find(*id).is_some_and(|el| el.w.follows_search());
        let mut all = order[from..].iter().copied().filter(is_list);
        let is_middle = |id: &Id| middles.iter().any(|at| self.along(at).iter().any(|el| el.node.id == *id));
        let Some(list) = all.clone().find(is_middle).or_else(|| all.next()) else { return false };
        self.core.set_focus(Some(list), true);
        e.is(NamedKey::Escape) || self.send(app, list, &Event::KeyDown(e.clone()), false)
    }

    /// Scrolls what is around the focus or, if there is no such thing, what is in the middle
    /// of the window or of the panel in front.
    fn scroll_by_key(&mut self, app: &mut S, e: &KeyEvent) -> bool {
        let Some(step) = ScrollStep::of(e, cfg!(target_os = "macos")) else { return false };
        let e = Event::Scroll(step);
        if let Some(at) = self.core.focus.and_then(|f| self.locate(f))
            && self.dispatch(app, &at, &e, true)
        {
            return true;
        }
        self.middles().iter().any(|at| self.dispatch(app, at, &e, true))
    }
    /// What is in the middle of the window, or of the panel in front.
    fn middles(&mut self) -> Vec<(Layer, Vec<usize>)> {
        let touch = std::mem::replace(&mut self.core.pointer_is_touch, false);
        let middles = self
            .reachable()
            .into_iter()
            .filter_map(|l| Some((l, self.drawn(l, self.tree(l)?.node.window_rect()).center())))
            .flat_map(|(l, p)| self.hits(p).into_iter().filter(move |h| h.0 == l))
            .collect();
        self.core.pointer_is_touch = touch;
        middles
    }

    #[cfg(test)]
    pub(crate) fn shortcut_count(&self) -> usize {
        self.shortcuts.len()
    }
    /// How often a button was pressed in a row.
    #[cfg(test)]
    pub(crate) fn clicks(&self) -> u32 {
        self.last_click.map_or(0, |c| c.3)
    }
    /// Where the pointer is, if it is in the window.
    pub(crate) fn pointer(&self) -> Option<Point> {
        self.pointer
    }

    /// Returns whether there was one.
    fn run_shortcut(&mut self, app: &mut S, e: &KeyEvent) -> bool {
        let modal = self.modal();
        let allowed = |layer: &Option<Id>| match (modal, layer) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(m), Some(id)) => self.overlays[m..].iter().any(|o| o.id == *id),
        };
        // An Enter that is still held down has opened the sheet, and is not the answer to it.
        if e.repeat && e.is(NamedKey::Enter) {
            return false;
        }
        // Rows that were scrolled away are gone, and so are their shortcuts.
        let hit = self.shortcuts.iter().find(|(l, id, s, _)| allowed(l) && s.matches(e) && self.find(*id).is_some());
        let Some(a) = hit.map(|s| s.3.clone()) else { return false };
        a(app, &mut Cx { core: &mut self.core });
        self.core.changed = true;
        self.core.rebuild = true;
        true
    }

    fn tab_order(&self) -> Vec<Id> {
        let mut order = Vec::new();
        for l in self.reachable().into_iter().rev() {
            if let Some(t) = self.tree(l) {
                t.focus_order(self.core.focus, &mut order);
            }
        }
        order
    }

    fn move_focus(&mut self, back: bool) {
        let order = self.tab_order();
        if order.is_empty() {
            return;
        }
        let n = order.len();
        let at = |id: Option<Id>| id.and_then(|f| order.iter().position(|i| *i == f));
        let from = self.tab_from.take().filter(|_| self.core.focus.is_none());
        let next = match (at(self.core.focus), at(from)) {
            (Some(i), _) | (None, Some(i)) if back => (i + n - 1) % n,
            (Some(i), _) => (i + 1) % n,
            (None, Some(i)) => i,
            _ if back => n - 1,
            _ => 0,
        };
        self.core.set_focus(Some(order[next]), true);
    }

    /// Moves the focus to the next sidebar, toolbar or page, past all that is in this one.
    fn next_pane(&mut self, back: bool) {
        let order = self.tab_order();
        let from = self.core.focus.or(self.tab_from);
        // The first stop of the Tab key in each, how many come before it, and where in between
        // the focus is.
        let mut panes: Vec<(Id, Id)> = Vec::new();
        let mut before = 0;
        for id in &order {
            if Some(*id) == from {
                before = panes.len();
            }
            if let Some(pane) = self.pane_of(*id).filter(|pane| panes.iter().all(|p| p.0 != *pane)) {
                panes.push((pane, *id));
            }
        }
        let n = panes.len();
        let now = from.and_then(|f| Some((self.pane_of(f)?, f)));
        let next = match now.and_then(|now| panes.iter().position(|p| p.0 == now.0)) {
            _ if n == 0 => return,
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            // At what separates two of them, such as the handle of a sidebar.
            None if back => (before + n - 1) % n,
            None => before % n,
        };
        if let Some(now) = now {
            self.left_panes.retain(|p| p.0 != now.0);
            self.left_panes.push(now);
        }
        // It goes on where it was.
        let (pane, first) = panes[next];
        let last = self.left_panes.iter().find(|p| p.0 == pane && order.contains(&p.1));
        self.core.set_focus(Some(last.map_or(first, |p| p.1)), true);
    }
    fn pane_of(&self, id: Id) -> Option<Id> {
        let (layer, path) = self.locate(id)?;
        let (mut el, mut pane) = (self.tree(layer)?, None);
        for i in path {
            let is_pane = el.w.pane(i);
            el = el.children.get(i)?;
            pane = if is_pane { Some(el.node.id) } else { pane };
        }
        pane
    }

    // ---- accessibility -------------------------------------------------------

    fn access_action(&mut self, app: &mut S, r: accesskit::ActionRequest) {
        use accesskit::{Action, ActionData};
        let id = Id(r.target_node.0);
        if self.find(id).is_some() && !self.is_reachable(id) {
            // Something has opened above it since the screen reader looked.
            return;
        }
        let e = match (r.action, r.data) {
            (Action::Focus, _) => {
                if self.find(id).is_none() {
                    return;
                }
                self.core.set_focus(Some(id), true);
                return;
            }
            (Action::Blur, _) => {
                self.core.set_focus(None, false);
                return;
            }
            (Action::Click | Action::Expand | Action::Collapse, _) => Event::Activate,
            (Action::Increment, _) => Event::Increment,
            (Action::Decrement, _) => Event::Decrement,
            (Action::SetValue, Some(ActionData::Value(v))) => Event::SetValue(v.into()),
            (Action::ReplaceSelectedText, Some(ActionData::Value(v))) => Event::ReplaceSelection(v.into()),
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(s))) => Event::SelectText(s),
            (Action::SetValue, Some(ActionData::NumericValue(v))) => Event::SetValue(v.to_string()),
            (Action::ScrollIntoView, _) => {
                // Screen readers also ask for a line of text, which is not an element.
                let part = || self.part(r.target_node).map(|(id, r)| (Id(id.0 as _), r));
                if let Some((id, r)) = self.place_of(id).map(|r| (id, r)).or_else(part) {
                    self.send(app, id, &Event::ScrollIntoView(r), true);
                }
                return;
            }
            _ => return,
        };
        // A part of an element, such as the month in a date.
        let owner = matches!(e, Event::Increment | Event::Decrement) && self.locate(id).is_none();
        let id = owner.then(|| self.part(r.target_node)).flatten().map_or(id, |(id, _)| Id(id.0));
        self.send(app, id, &e, false);
    }

    /// The owner and the window rectangle of a node that only exists for assistive
    /// technology.
    fn part(&self, id: accesskit::NodeId) -> Option<(accesskit::NodeId, Rect)> {
        let nodes = self.access_tree("").nodes;
        let b = nodes.iter().find(|n| n.0 == id)?.1.bounds()?;
        let owner = nodes.iter().find(|n| n.1.children().contains(&id))?.0;
        let v = |v: f64| (v / self.core.scale as f64) as f32;
        Some((owner, Rect::from_points(pt(v(b.x0), v(b.y0)), pt(v(b.x1), v(b.y1)))))
    }

    /// Describes the whole window in the way that the system understands best.
    pub fn access_tree_for_system(&self, title: &str) -> accesskit::TreeUpdate {
        let tree = self.access_tree(title);
        #[cfg(not(any(windows, target_os = "macos")))]
        let tree = crate::at_spi::put_into_words(tree);
        tree
    }

    /// Describes the whole window to assistive technology.
    pub fn access_tree(&self, title: &str) -> accesskit::TreeUpdate {
        self.speak();
        use accesskit::{Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
        let mut nodes = Vec::new();
        let mut top = Vec::new();
        for l in self.reachable().into_iter().rev() {
            let first = nodes.len();
            if let Some(t) = self.tree(l) {
                access_nodes(t, &self.core, &mut nodes, &mut top);
            }
            if let Some(f) = self.flight(l) {
                let k = self.core.scale as f64;
                for (_, n) in &mut nodes[first..] {
                    let Some(b) = n.bounds() else { continue };
                    let [x, y, right, bottom] = [b.x0, b.y0, b.x1, b.y1].map(|v| (v / k) as f32);
                    n.set_bounds(access_rect(f.drawn(rect(x, y, right - x, bottom - y)), self.core.scale));
                }
            }
        }
        let (n, said) = &self.core.announcement;
        if !said.is_empty() {
            let mut status = Node::new(Role::Status);
            status.set_label(said.clone());
            status.set_live(accesskit::Live::Polite);
            // What appears is read, also when it is the same again.
            let id = NodeId(ROOT.child(("announcement", n)).0 as _);
            nodes.push((id, status));
            top.push(id);
        }
        let mut root = Node::new(Role::Window);
        root.set_label(title);
        root.set_children(top);
        if self.core.margin > 0.0 {
            // The system places it by the whole window.
            let m = (self.core.margin * self.core.scale) as f64;
            root.set_transform(accesskit::Affine::translate((m, m)));
        }
        let known = |id: Id| nodes.iter().any(|(n, _): &(NodeId, Node)| n.0 == id.0);
        let focus = self.core.focus.filter(|f| known(*f)).unwrap_or(ROOT);
        nodes.push((NodeId(ROOT.0 as _), root));
        TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(NodeId(ROOT.0 as _))),
            tree_id: TreeId::ROOT,
            focus: NodeId(focus.0 as _),
        }
    }
}

fn access_nodes<S: 'static>(
    el: &El<S>,
    core: &Core,
    nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
    parent: &mut Vec<accesskit::NodeId>,
) {
    use accesskit::Role;
    let cx = crate::el::AccessCx::new(core, &el.node);
    let own = el.w.access(&cx);
    let (one, active) = (cx.one.get(), cx.active.get());
    let (parts, description) = (cx.parts.into_inner(), cx.description.into_inner());
    let own = own.filter(|n| stands_alone(el, n));
    let mut kids = Vec::new();
    let (first, before) = (nodes.len(), parent.len());
    if one
        && el.wraps
        && let Some(label) = own.as_ref().and_then(|n| n.label())
        && let Some(id) = labelled(el, core)
    {
        el.children.iter().for_each(|c| access_nodes(c, core, nodes, parent));
        // It comes after what is inside of it.
        let Some(at) = nodes[first..].iter().position(|n| n.0 == id).map(|i| first + i) else { return };
        nodes[at].1.set_label(label);
        if nodes[at].1.role() == Role::Button && !nodes[first..at].iter().any(|(_, k)| does_something(k)) {
            nodes[at].1.clear_children();
            nodes.drain(first..at);
        }
        return;
    }
    if own.is_some() {
        kids.extend(parts.iter().map(|p| p.0));
    }
    if !el.w.inert() {
        for c in el.reading_order() {
            access_nodes(c, core, nodes, if own.is_some() { &mut kids } else { &mut *parent });
        }
    }
    if let Some(mut n) = own {
        n.set_bounds(access_rect(el.node.window_rect(), core.scale));
        let named_by_content =
            matches!(n.role(), Role::ListItem | Role::TreeItem | Role::Row | Role::Cell | Role::Button | Role::Heading);
        // The words beside a switch or a slider are for the eyes if it has the same name.
        if let Some((_, words)) = first.checked_sub(1).map(|i| &mut nodes[i]).filter(|w| parent.last() == Some(&w.0))
            && words.role() == Role::Label
            && !matches!(n.role(), Role::Label | Role::Heading)
            && words.value().is_some_and(|w| Some(w) == n.label())
        {
            words.set_hidden();
        }
        if n.label().is_none() && named_by_content {
            // Rows are announced as a whole, but only know their content as children.
            let parts: Vec<_> = nodes[first..]
                .iter()
                .filter(|(id, k)| kids.contains(id) && k.role() != Role::DisclosureTriangle && !k.is_hidden())
                .filter_map(|(_, k)| k.label().or(k.value()))
                .collect();
            let label = parts.join(", ");
            if !label.is_empty() {
                n.set_label(label);
            }
        }
        if n.role() == Role::Heading && n.label().is_none() {
            return;
        }
        if one && !nodes[first..].iter().any(|(_, k)| does_something(k)) {
            nodes.truncate(first);
            kids.clear();
        }
        let framed = |k: &(accesskit::NodeId, accesskit::Node)| kids == [k.0] && k.1.role() == Role::AlertDialog;
        if n.role() == Role::Dialog && nodes[first..].iter().any(framed) {
            return parent.extend(kids);
        }
        if n.role() == Role::Dialog && n.label().is_none() {
            // The first text is the title, or all there is.
            let first = nodes[first..].iter().find(|(_, k)| matches!(k.role(), Role::Heading | Role::Label));
            if let Some(t) = first.and_then(|(_, k)| k.label().or(k.value())).map(str::to_owned) {
                n.set_label(t);
            }
        }
        if n.role() == Role::Table && !kids.is_empty() {
            // The Tab key gets to the rows first, but the names of the columns explain them.
            kids.rotate_left(1);
        }
        if n.role() == Role::Group && n.label().is_none() {
            // Groups are called what their heading says.
            let heading = nodes[first..].iter().find(|(id, k)| kids.first() == Some(id) && k.role() == Role::Heading);
            n.set_labelled_by(heading.map(|h| h.0).into_iter().collect::<Vec<_>>());
        }
        if let Some(c) = active.and_then(|i| el.children.get(i)) {
            n.set_active_descendant(accesskit::NodeId(c.node.id.0 as _));
        }
        if !kids.is_empty() {
            n.set_children(kids);
        }
        if el.is_tab_stop() {
            n.add_action(accesskit::Action::Focus);
        }
        let id = accesskit::NodeId(el.node.id.0 as _);
        nodes.push((id, n));
        nodes.extend(parts);
        parent.push(id);
    }
    let Some(t) = description.filter(|t| !t.is_empty()) else { return };
    let inside = parent.get(before).and_then(|id| nodes[first..].iter_mut().find(|n| n.0 == *id));
    if let Some((_, n)) = inside {
        // Hearing the same words twice helps nobody.
        if n.label() != Some(t.as_str()) && n.value() != Some(t.as_str()) {
            let all = n.description().map_or_else(|| t.clone(), |d| format!("{d} {t}"));
            n.set_description(all);
            n.set_tooltip(t);
        }
    } else {
        // Nothing else says what this is, as with a lone icon.
        let mut n = accesskit::Node::new(Role::Group);
        n.set_label(t);
        n.set_bounds(access_rect(el.node.window_rect(), core.scale));
        let id = accesskit::NodeId(el.node.id.0 as _);
        nodes.push((id, n));
        parent.push(id);
    }
}

/// What a key does in every app on macOS, where it belongs to the menu of the window.
fn window_command(e: &KeyEvent) -> Option<Command> {
    let is = |s: &str| !e.repeat && Shortcut::parse(s).is_some_and(|s| s.matches(e));
    match () {
        _ if is("meta+w") => Some(Command::CloseWindow),
        _ if is("meta+m") => Some(Command::Minimize),
        _ if is("ctrl+meta+f") => Some(Command::ToggleFullscreen),
        _ => None,
    }
}

/// Whether there is more to do with a node than to read it.
/// What reacts to taps is a button, unless it is the ground that buttons are on.
fn stands_alone<S: 'static>(el: &El<S>, n: &accesskit::Node) -> bool {
    n.role() != accesskit::Role::Button || n.label().is_some() || el.is_tab_stop()
}

/// The control that a label is put on, with nothing in between that has room for others.
fn labelled<S: 'static>(el: &El<S>, core: &Core) -> Option<accesskit::NodeId> {
    let inner = el.children.first()?;
    let node = inner.w.access(&crate::el::AccessCx::new(core, &inner.node));
    match node.filter(|n| stands_alone(inner, n)) {
        Some(n) => (does_something(&n) || inner.w.focusable()).then_some(accesskit::NodeId(inner.node.id.0 as _)),
        None if inner.wraps && !inner.w.inert() => labelled(inner, core),
        None => None,
    }
}

fn does_something(n: &accesskit::Node) -> bool {
    use accesskit::Action::*;
    n.live().is_some() || [Click, Focus, Increment, SetValue].iter().any(|a| n.supports_action(*a))
}

/// Assistive technology counts in device pixels.
pub(crate) fn access_rect(r: Rect, scale: f32) -> accesskit::Rect {
    let k = scale as f64;
    accesskit::Rect { x0: r.x as f64 * k, y0: r.y as f64 * k, x1: r.right() as f64 * k, y1: r.bottom() as f64 * k }
}

fn find_key<S: 'static>(el: &El<S>, k: u64) -> Option<Id> {
    if el.key == Some(k) {
        // The key may be on a wrapper such as padding; focus what is inside.
        let mut order = Vec::new();
        el.focus_order(None, &mut order);
        return order.first().copied();
    }
    el.children.iter().find_map(|c| find_key(c, k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    #[test]
    fn shortcuts_of_rows_that_were_scrolled_away_are_forgotten() {
        use crate::{Harness, View, lazy_list, pt, text};
        let view = |_: &u32, _: &ViewCx| {
            let row = |_: &u32, i: usize| text(format!("row {i}")).shortcut("cmd+k", |n: &mut u32, _| *n += 1);
            lazy_list(1_000_000, row).row_height(20.0).el()
        };
        let mut h = Harness::with_size(0, 300.0, 400.0, view);
        for _ in 0..1000 {
            h.wheel(pt(100.0, 200.0), -400.0);
        }
        let known = h.ui.shortcut_count();
        assert!(known > 10 && known < 500, "{known}");
        h.shortcut("cmd+k");
        assert_eq!(h.state, 1);
    }

    #[test]
    fn keys_of_the_menu_that_every_mac_app_has() {
        let command = |key: &str, mods, repeat| {
            window_command(&KeyEvent { key: Key::Character(key.into()), text: None, mods, repeat })
        };
        let meta = Modifiers { meta: true, ..Modifiers::NONE };
        let both = Modifiers { ctrl: true, ..meta };
        assert_eq!(command("w", meta, false), Some(Command::CloseWindow));
        assert_eq!(command("m", meta, false), Some(Command::Minimize));
        assert_eq!(command("f", both, false), Some(Command::ToggleFullscreen));
        assert_eq!(command("w", meta, true), None, "holding it does not close one window after another");
        assert_eq!(command("w", Modifiers::NONE, false), None);
        assert_eq!(command("w", Modifiers { shift: true, ..meta }, false), None);
    }

    #[derive(Default)]
    struct Form {
        on: [bool; 32],
        value: f32,
        text: String,
        section: usize,
    }
    fn long_page(app: &Form, cx: &ViewCx) -> El<Form> {
        let blue = cx.theme.colors.blue;
        let block = |i: usize| -> El<Form> {
            match i % 8 {
                0 => toggle(format!("Switch {i}"), Binding::new(app.on[i], move |a: &mut Form, v, _| a.on[i] = v)).el(),
                1 => slider(0.0..=1.0, bind!(app.value)).el(),
                2 => button(format!("Button {i}")).on_press(move |a: &mut Form, _| a.on[i] ^= true).el(),
                3 => text_field(bind!(app.text)).label(format!("Field {i}")).el(),
                4 => row((spinner(), text("Something goes on"), progress_ring(app.value))).gap(8.0).el(),
                5 => scroll(column((0..12).map(|n| text(format!("Line {n}"))).collect::<Vec<_>>())).height(80.0).el(),
                6 => segmented([(0, "One"), (1, "Two"), (2, "Three")], bind!(app.section)).el(),
                _ => card(text("Shadow")).background(blue, 8.0).offset(0.0, i as f32 * 3.0).el(),
            }
        };
        let blocks = (0..32).map(|i| block(i).padding(6.0).el()).collect::<Vec<_>>();
        scroll(column(blocks).gap(10.0).padding(20.0)).el()
    }

    #[test]
    fn what_is_out_of_sight_is_not_painted_and_nobody_can_tell() {
        let mut state = 9u32;
        let mut rng = |n: u32| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) % n
        };
        for direction in [LayoutDirection::LeftToRight, LayoutDirection::RightToLeft] {
            let settings = Settings { direction: Some(direction), ..Default::default() };
            let mut all = [(); 2].map(|_| Harness::with_size(Form::default(), 400.0, 500.0, long_page));
            all.iter_mut().for_each(|h| h.settings(settings.clone()));
            let mut painted = [0; 2];
            for step in 0..600 {
                let p = pt(rng(400) as f32, rng(500) as f32);
                let (what, dy) = (rng(9), rng(1200) as f32 - 600.0);
                for (i, h) in all.iter_mut().enumerate() {
                    // The second one always paints everything.
                    h.ui.core.repaint |= i == 1;
                    match what {
                        0..=2 => h.wheel(p, dy),
                        3 => h.move_to(p),
                        4 => h.click(p),
                        5 => h.key(NamedKey::Tab),
                        6 => h.key(NamedKey::PageDown),
                        _ => {}
                    }
                    for _ in 0..4 {
                        h.ui.core.repaint |= i == 1;
                        h.frame();
                    }
                    painted[i] += h.work().painted;
                }
                let [a, b] = all.each_ref().map(|h| h.drawn());
                let apart = a.iter().zip(&b).find(|(a, b)| Drawn { id: b.id, ..(*a).clone() } != **b);
                assert!(
                    a.len() == b.len() && apart.is_none(),
                    "{direction:?}, step {step}, {what} at {p:?}: {apart:?}"
                );
            }
            // Most steps are more than scrolling, and paint everything.
            assert!(painted[0] * 5 < painted[1] * 4, "{painted:?}");
        }
    }
}
