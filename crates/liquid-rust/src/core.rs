//! State shared by all widgets in a window, and [`Cx`], the app-facing view of it.

use std::any::{Any, type_name};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use crate::el::Id;
use crate::event::Cursor;
use crate::files::Asking;
use crate::overlay::key_of;
use crate::sides::Sides;
use crate::widgets::editing::{EditCommand, Edits};
use crate::{
    Animatable, Animated, Appearance, Color, Edge, LayoutDirection, Locale, Rect, Size, Spring, SystemSettings,
    TextSystem, Theme,
};

/// Appearance choices that apply to the whole app. They come on top of what the user has
/// set for all apps, which is always respected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// `None` follows the system.
    pub appearance: Option<Appearance>,
    /// The colour of prominent controls and of what is selected. `None` is blue.
    pub accent: Option<Color>,
    /// The languages in which the app has its own text, the one for everybody else first.
    /// Only English if there are none. See [`App::languages`](crate::App::languages).
    pub languages: Vec<String>,
    /// The language that the user has chosen in the app. `None` follows the system.
    pub language: Option<String>,
    /// The region whose customs count for dates and numbers, such as `CH`. `None` follows the
    /// system.
    pub region: Option<String>,
    /// Which way the interface runs. `None` follows the language.
    pub direction: Option<LayoutDirection>,
    /// How much larger to draw everything, on top of the size that the user has set for text
    /// in the system. `None` is the usual size, and `Some(1.25)` a quarter more. A
    /// [`Harness`](crate::Harness) leaves it alone, since a larger zoom is the same as a
    /// smaller window.
    pub zoom: Option<f32>,
    /// Replaces movement with changes that are instant or fade.
    pub reduce_motion: bool,
    /// Replaces glass with solid surfaces.
    pub reduce_transparency: bool,
    /// Makes text and lines stand out more.
    pub increase_contrast: bool,
}
impl Settings {
    /// The factor between what the system calls a logical pixel and what the interface does.
    pub(crate) fn zoom(&self, text_scale: f32) -> f64 {
        let zoom = f64::from(self.zoom.unwrap_or(1.0)) * f64::from(text_scale);
        if zoom.is_finite() { zoom.clamp(0.5, 4.0) } else { 1.0 }
    }
    pub(crate) fn theme(&self, system: &SystemSettings) -> Theme {
        let mut t = Theme::new(self.appearance.unwrap_or(system.appearance));
        if let Some(c) = self.accent {
            t = t.accent(c);
        }
        t.reduce_motion = self.reduce_motion || system.reduce_motion;
        if self.reduce_transparency || system.reduce_transparency {
            t = t.reduce_transparency();
        }
        if self.increase_contrast || system.increase_contrast {
            t = t.increase_contrast();
        }
        t
    }
}

/// What the interface did to get up to date. See [`Harness::work`](crate::Harness::work).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Elements that were created, by the view function, by widgets and by lists for rows that
    /// came into view.
    pub built: usize,
    /// How many times an element was laid out.
    pub laid_out: usize,
    /// How many times an element was painted.
    pub painted: usize,
    /// Texts that had to be shaped and broken into lines, because they are not in the cache.
    pub shaped: usize,
    /// How long the view function ran, and everything that belongs to it.
    pub building: Duration,
    /// How long finding out sizes and places took.
    pub laying_out: Duration,
    /// How long painting took, up to a finished [`Scene`](crate::Scene).
    pub painting: Duration,
}

/// What elements may look different in, apart from their environment.
#[derive(Clone, PartialEq)]
pub(crate) struct Circumstances {
    window: (Size, f32, bool),
    filled: (bool, bool, bool),
    files_over: bool,
    settings: crate::Settings,
    system: crate::SystemSettings,
    /// How often [`Local`](crate::Local) state has changed.
    local: u64,
}

/// What an element asks for while it is painted, other than to be drawn. If that is nothing, it
/// will look the same the next time.
#[derive(Default, PartialEq)]
pub(crate) struct Wishes {
    frame: bool,
    endless: bool,
    relayout: bool,
    layout_moves: bool,
    rebuild: bool,
    involved: bool,
    wake_at: Option<f64>,
}

/// Requests to whatever hosts the interface: the window shell or a test harness.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Closes the window. See [`Cx::close_window`].
    CloseWindow,
    /// Hides the window in the taskbar or Dock.
    Minimize,
    /// Fills the screen, or goes back to the size before.
    ToggleMaximize,
    /// Hides everything but the window, or goes back.
    ToggleFullscreen,
    /// Lets the user move the window; valid while the primary button is pressed.
    DragWindow,
    /// Opens the system's menu for the window at the pointer. macOS has none.
    ShowWindowMenu,
    /// Lets the user resize the window from an edge or corner.
    ResizeWindow(Option<Edge>, Option<Edge>),
    /// Changes what the title bar says.
    SetTitle(String),
    /// Opens, or brings to the front, a window registered with the app.
    OpenWindow(String),
    /// Shows an address in the browser, or in the app for its scheme.
    OpenUrl(String),
    /// Shows a file or a folder in the file manager.
    RevealFile(PathBuf),
    /// Changes the settings of the app in all windows.
    Settings(Settings),
    /// Ends the app.
    Quit,
}

pub(crate) struct Timer {
    pub at: f64,
    pub run: Box<dyn Any>,
}

/// The longest time in seconds between an input and the frame that shows its effect, for
/// which motion makes up. Longer ones would let it skip ahead.
const START_WITHIN: f64 = 0.035;

/// Folds a tab bar while content scrolls down beneath it.
#[derive(Default)]
pub(crate) struct TabFold {
    /// The tab bar on screen wants this.
    pub enabled: bool,
    pub folded: bool,
    /// How far it has folded, for the view that places it.
    pub amount: f32,
    /// Distance scrolled in the same direction so far.
    travel: f64,
    /// How far the areas beneath the bar were scrolled, and when they were last seen.
    seen: Vec<(Id, f64, f64)>,
}

/// Says that something in the app cannot work, such as a window that opens by a name which no
/// window has. While the app is being developed, this goes to the terminal unless a logger
/// listens, because nobody would look for it.
pub(crate) fn mistake(m: &str) {
    if cfg!(debug_assertions) && log::max_level() < log::Level::Error {
        eprintln!("liquid-rust: {m}");
    }
    log::error!("{m}");
}

pub(crate) struct Core {
    /// What was said about [mistakes](mistake). Once is enough.
    pub mistakes: Vec<String>,
    pub text: Rc<RefCell<TextSystem>>,
    pub now: f64,
    /// When something last happened that motion can be the answer to.
    pub cause: f64,
    pub scale: f32,
    pub window: Size,
    pub window_active: bool,
    pub maximized: bool,
    /// Some edges of the window touch something, or all of it fills the screen, without it
    /// being maximised.
    pub tiled: bool,
    pub fullscreen: bool,
    /// The app may round the window's corners itself.
    pub round_corners: bool,
    /// Room around what the app draws, for the shadow of the window. Nothing in here knows
    /// about it otherwise: all positions and sizes are those of the content.
    pub margin: f32,
    /// How far into the margin the edges of the window can be grabbed.
    pub grip: f32,
    /// The window can have a shadow without a margin.
    pub shadowed: bool,
    /// The radius of the window's corners and the strength of its shadow.
    pub shadow: (f32, f32),
    /// How much a window frame covers of what is behind the window.
    pub frame_opacity: f32,
    /// The interface brings its own window frame, which also draws the background.
    pub framed: bool,
    /// The user holds files over the window.
    pub files_over: bool,
    /// What the pointer carries to another place, and what would take it.
    pub dragged: Option<Id>,
    pub drop_target: Option<Id>,
    /// Where in it, if that is a column.
    pub drop_place: Option<crate::widgets::drag::Place>,
    pub hover: Vec<Id>,
    pub capture: Option<Id>,
    pub capture_locked: bool,
    /// What was pressed only waits for the release, so a drag may take over.
    pub soft_press: bool,
    /// The button whose release ends the capture.
    pub capture_button: crate::PointerButton,
    pub focus: Option<Id>,
    pub focus_visible: bool,
    pub focus_changes: Vec<(Option<Id>, Option<Id>)>,
    /// What gets the focus back after a dialog, to go on where the user was.
    pub focus_back: Option<Id>,
    /// How much of an overlay's own way in the user has left of it, for what is behind it.
    /// Set during its layout.
    pub overlay_shown: f32,
    /// How far below its place an overlay is while the user drags it. Set during its layout.
    pub overlay_shift: f32,
    /// Pixels per second at which the user threw away an overlay.
    pub thrown: f32,
    /// A sheet that can become higher, which it does before what is in it scrolls on.
    pub grows: Option<Id>,
    /// Elements of which it has to be known what they draw, and which part of the scene that is.
    pub marks: Vec<(Id, std::ops::Range<usize>)>,
    /// Focus rings that can be seen, and whether they were drawn in this frame.
    pub rings: Vec<(Id, Animated<f32>, bool)>,
    /// Which side small glass is on.
    pub sides: Sides,
    /// Element key that should receive focus after the next layout.
    pub focus_key: Option<u64>,
    /// What screen readers were last asked to say, and how many times they were.
    pub announcement: (u64, String),
    pub frame: bool,
    /// The next frame is only for motion that has no end.
    pub endless: bool,
    pub relayout: bool,
    /// Something animates in layout, which has to run again in the next frame.
    pub layout_moves: bool,
    pub rebuild: bool,
    /// The elements that asked for a rebuild or a new layout.
    pub stirred: Vec<Id>,
    /// The elements that overlays belong to.
    pub overlay_owners: Vec<Id>,
    /// The app's state was used for a layout.
    pub uses_app: Cell<bool>,
    /// The app's state may have changed, which other windows need to know.
    pub changed: bool,
    pub wake_at: Option<f64>,
    /// What the user is doing concerns the element that is being painted, or one inside.
    pub involved: bool,
    /// The system shows the menus of [`menu_bar`](crate::menu_bar()), so the window does not.
    pub system_menus: bool,
    /// The menus, or what can be done with them, may have changed. Reset by who shows them.
    pub menus_changed: bool,
    /// What can be done to the text that has the focus, or had it before a menu opened.
    pub edits: Edits,
    /// For which of these commands the app has shortcuts of its own.
    pub own_edits: Edits,
    /// What should be done to that text once no menu is open.
    pub edit: Option<EditCommand>,
    /// Everything has to be painted, also what cannot be seen, because something happened that
    /// any element may react to.
    pub repaint: bool,
    pub dismiss: Option<(Id, bool)>,
    /// The pointer was a finger on the screen when it was seen last.
    pub pointer_is_touch: bool,
    /// The element that used up the last event.
    pub stopped_by: Option<Id>,
    /// A click that an element leaves to the ones around it.
    pub passed: Option<(Id, crate::PointerEvent)>,
    /// Where the app draws a button that maximises the window as those of Windows do.
    pub maximize_button: Option<Rect>,
    pub ime_area: Option<Rect>,
    /// The input method has to forget what it was composing.
    pub ime_restart: bool,
    /// Part of an element, relative to it, that should be scrolled into view.
    pub reveal: Option<(Id, Rect)>,
    /// The element that has the pointer wants to hear of it again after its content moved.
    pub point_again: Option<Id>,
    /// What is pressed has become something else, which nobody has pressed.
    pub not_meant: bool,
    /// When a button or key was last pressed.
    pub last_press: f64,
    /// How long the event that is being handled may have waited for its turn.
    pub waited: f64,
    /// Seconds within which a second click makes a double click.
    pub double_click: f64,
    pub cursor: Cursor,
    pub commands: Vec<Command>,
    pub asking: Asking,
    pub timers: Vec<Timer>,
    pub clipboard: Clipboard,
    /// What the classic control keys of macOS cut and insert instead of the clipboard.
    pub killed: String,
    /// The key being handled belongs to the text it was pressed in, even if that has no use
    /// for it, so it must not scroll.
    pub key_taken: bool,
    /// The key goes on in the list after this, such as what a search field has found.
    pub leaves_search: bool,
    /// The layout has found something to change in the app's state before anything is drawn.
    pub before_paint: bool,
    /// What was pressed last can be dragged away.
    pub can_carry: bool,
    pub proxy: Box<dyn Any>,
    /// The type of the app's state, for error messages.
    pub state_name: &'static str,
    pub settings: Settings,
    /// What follows from the settings.
    pub locale: Rc<Locale>,
    /// Height of a tab bar at the bottom of the window.
    pub tabs: f32,
    pub fold: TabFold,
    pub system: SystemSettings,
    pub work: Work,
}
impl Core {
    pub fn new<S: 'static>(text: Rc<RefCell<TextSystem>>, proxy: Proxy<S>, clipboard: Clipboard) -> Self {
        Core {
            mistakes: Vec::new(),
            text,
            now: 0.0,
            cause: f64::NEG_INFINITY,
            scale: 1.0,
            window: Size::ZERO,
            window_active: true,
            maximized: false,
            tiled: false,
            fullscreen: false,
            round_corners: true,
            margin: 0.0,
            grip: 0.0,
            shadowed: false,
            shadow: (0.0, 0.0),
            frame_opacity: 1.0,
            framed: false,
            files_over: false,
            hover: Vec::new(),
            capture: None,
            capture_locked: false,
            soft_press: false,
            dragged: None,
            drop_target: None,
            drop_place: None,
            capture_button: Default::default(),
            focus: None,
            focus_visible: false,
            focus_changes: Vec::new(),
            focus_back: None,
            overlay_shown: 1.0,
            overlay_shift: 0.0,
            thrown: 0.0,
            grows: None,
            marks: Vec::new(),
            rings: Vec::new(),
            sides: Sides::default(),
            focus_key: None,
            announcement: (0, String::new()),
            tabs: 0.0,
            fold: TabFold::default(),
            frame: true,
            endless: false,
            relayout: true,
            layout_moves: false,
            rebuild: true,
            stirred: Vec::new(),
            overlay_owners: Vec::new(),
            uses_app: Cell::new(false),
            changed: false,
            wake_at: None,
            involved: false,
            system_menus: false,
            menus_changed: true,
            edits: Edits::default(),
            own_edits: Edits::default(),
            edit: None,
            repaint: true,
            dismiss: None,
            pointer_is_touch: false,
            stopped_by: None,
            passed: None,
            maximize_button: None,
            ime_area: None,
            ime_restart: false,
            reveal: None,
            point_again: None,
            not_meant: false,
            last_press: f64::NEG_INFINITY,
            waited: 0.0,
            double_click: 0.4,
            cursor: Cursor::Default,
            commands: Vec::new(),
            asking: Asking::default(),
            timers: Vec::new(),
            clipboard,
            proxy: Box::new(proxy),
            state_name: type_name::<S>(),
            killed: String::new(),
            key_taken: false,
            leaves_search: false,
            before_paint: false,
            can_carry: false,
            settings: Settings::default(),
            locale: Rc::default(),
            system: SystemSettings::default(),
            work: Work::default(),
        }
    }
    pub fn circumstances(&self) -> Circumstances {
        Circumstances {
            window: (self.window, self.scale, self.window_active),
            filled: (self.maximized, self.tiled, self.fullscreen),
            files_over: self.files_over,
            settings: self.settings.clone(),
            system: self.system.clone(),
            local: crate::widgets::state::CHANGES.get(),
        }
    }
    pub fn take_wishes(&mut self) -> Wishes {
        use std::mem::take;
        Wishes {
            frame: take(&mut self.frame),
            endless: take(&mut self.endless),
            relayout: take(&mut self.relayout),
            layout_moves: take(&mut self.layout_moves),
            rebuild: take(&mut self.rebuild),
            involved: take(&mut self.involved),
            wake_at: take(&mut self.wake_at),
        }
    }
    pub fn add_wishes(&mut self, w: Wishes) {
        self.frame |= w.frame;
        self.endless |= w.endless;
        self.relayout |= w.relayout;
        self.layout_moves |= w.layout_moves;
        self.rebuild |= w.rebuild;
        self.involved |= w.involved;
        self.wake_at = self.wake_at.into_iter().chain(w.wake_at).reduce(f64::min);
    }
    /// Whether an element is under the pointer or has the focus.
    pub fn involves(&self, id: Id) -> bool {
        self.focus == Some(id) || self.capture == Some(id) || self.hover.contains(&id)
    }
    /// Says that something in the app [cannot work](mistake).
    pub fn mistake(&mut self, m: String) {
        if !self.mistakes.contains(&m) {
            mistake(&m);
            self.mistakes.push(m);
        }
    }
    #[must_use = "a value that moves needs another frame"]
    pub fn animate<T: Animatable>(&mut self, a: &mut Animated<T>, target: T, s: Spring, reduce: bool) -> bool {
        if reduce {
            a.snap(target);
            return false;
        }
        a.set_target(target);
        // What an input or a timer sets in motion begins at that moment. The frame that
        // shows it may come a little later, and would otherwise look the same as the one before.
        if (0.0..START_WITHIN).contains(&(self.now - self.cause)) {
            a.begin_at(self.cause);
        }
        a.tick(self.now, s)
    }
    /// The app's proxy, for callbacks that name the type of its state. Naming another one
    /// compiles but cannot work, and going on as if nothing were wrong would be hard to find.
    #[track_caller]
    pub fn expect_state<S: 'static>(&self) -> &Proxy<S> {
        match self.proxy.downcast_ref() {
            Some(p) => p,
            None => panic!("this is for an app with the state `{}`, but it is `{}`", type_name::<S>(), self.state_name),
        }
    }
    /// Rounds a distance to whole device pixels. Text and icons sit on them, and would
    /// otherwise move unevenly against the shapes around them.
    pub fn to_pixels(&self, d: f32) -> f32 {
        (d * self.scale).round() / self.scale
    }
    /// Tells the tab bar that the scroll area `id` in `view` shows its content from `at` on.
    /// `shifted` is how much of that nobody has scrolled: the content above it grew.
    pub fn scrolled(&mut self, id: Id, view: Rect, at: f64, shifted: f64) {
        let beneath = view.bottom() > self.window.h - self.tabs;
        // Something small that comes into view is part of what is being read.
        if !self.fold.enabled || !beneath || view.h < self.window.h / 2.0 {
            return;
        }
        let (now, f) = (self.now, &mut self.fold);
        let moved = f.seen.iter().find(|s| s.0 == id).map_or(0.0, |s| at - shifted - s.1);
        // Areas that have not been seen for a while belong to pages that were left.
        let fresh = !f.seen.iter().any(|s| s.0 == id && now - s.2 < 0.5);
        f.seen.retain(|s| s.0 != id && now - s.2 < 0.5);
        f.seen.push((id, at - shifted, now));
        if moved == 0.0 && !fresh {
            return;
        }
        f.travel = if f.travel * moved < 0.0 { moved } else { f.travel + moved };
        if at <= 1.0 || f.travel < -10.0 {
            self.fold_tabs(false);
        } else if f.travel > 30.0 {
            self.fold_tabs(true);
        }
    }
    pub fn fold_tabs(&mut self, on: bool) {
        self.fold.travel = 0.0;
        if self.fold.folded != on {
            self.fold.folded = on;
            self.layout_moves = true;
        }
    }
    /// How far the focus ring of an element has appeared, from 0 to 1.
    pub fn ring(&mut self, id: Id, on: bool, reduce: bool) -> f32 {
        let i = match self.rings.iter().position(|r| r.0 == id) {
            Some(i) => i,
            None if on => {
                self.rings.push((id, Animated::new(0.0), true));
                self.rings.len() - 1
            }
            None => return 0.0,
        };
        let mut a = std::mem::take(&mut self.rings[i].1);
        let spring = if on { Spring::FADE } else { Spring::QUICK };
        self.frame |= self.animate(&mut a, on as u8 as f32, spring, reduce);
        let t = a.value();
        self.rings[i] = (id, a, on || t > 0.0);
        t
    }
    pub fn return_focus(&mut self, id: Option<Id>, visible: bool) {
        self.focus_back = id;
        self.set_focus(id, visible);
    }
    pub fn set_focus(&mut self, id: Option<Id>, visible: bool) {
        if self.focus != id {
            self.focus_changes.push((self.focus, id));
            self.focus = id;
        }
        self.focus_visible = visible;
        self.frame = true;
    }
}

/// The system clipboard, or a private one in tests and where there is no system one.
#[derive(Clone)]
pub(crate) struct Clipboard(Rc<RefCell<ClipboardKind>>);
enum ClipboardKind {
    Local {
        text: String,
        primary: String,
    },
    /// Opened on first use, because connecting can be slow.
    System(Option<arboard::Clipboard>),
}
impl ClipboardKind {
    fn empty() -> Self {
        ClipboardKind::Local { text: String::new(), primary: String::new() }
    }
}
impl Clipboard {
    /// Whether the system has a primary selection: what was selected last in any window,
    /// for pasting with the middle mouse button.
    pub const PRIMARY: bool = cfg!(not(any(windows, target_os = "macos")));

    pub fn local() -> Self {
        Clipboard(Rc::new(RefCell::new(ClipboardKind::empty())))
    }
    pub fn system() -> Self {
        Clipboard(Rc::new(RefCell::new(ClipboardKind::System(None))))
    }
    fn open(k: &mut ClipboardKind) {
        if let ClipboardKind::System(c @ None) = k {
            match arboard::Clipboard::new() {
                Ok(n) => *c = Some(n),
                Err(e) => {
                    log::warn!("system clipboard unavailable: {e}");
                    *k = ClipboardKind::empty();
                }
            }
        }
    }
    fn get(&self) -> Option<String> {
        let mut k = self.0.borrow_mut();
        Self::open(&mut k);
        match &mut *k {
            ClipboardKind::Local { text, .. } => Some(text.clone()).filter(|s| !s.is_empty()),
            ClipboardKind::System(c) => c.as_mut()?.get_text().ok(),
        }
    }
    fn set(&self, t: String) {
        let mut k = self.0.borrow_mut();
        Self::open(&mut k);
        match &mut *k {
            ClipboardKind::Local { text, .. } => *text = t,
            ClipboardKind::System(c) => {
                if let Some(Err(e)) = c.as_mut().map(|c| c.set_text(t)) {
                    log::warn!("could not write to the clipboard: {e}");
                }
            }
        }
    }
    /// The primary selection. Always `None` where there is no such thing.
    pub fn primary(&self) -> Option<String> {
        if !Self::PRIMARY {
            return None;
        }
        let mut k = self.0.borrow_mut();
        Self::open(&mut k);
        let text = match &mut *k {
            ClipboardKind::Local { primary, .. } => Some(primary.clone()),
            #[cfg(not(any(windows, target_os = "macos")))]
            ClipboardKind::System(c) => {
                use arboard::{GetExtLinux, LinuxClipboardKind};
                c.as_mut()?.get().clipboard(LinuxClipboardKind::Primary).text().ok()
            }
            #[cfg(any(windows, target_os = "macos"))]
            ClipboardKind::System(_) => None,
        };
        text.filter(|s| !s.is_empty())
    }
    pub fn set_primary(&self, t: &str) {
        if !Self::PRIMARY {
            return;
        }
        let mut k = self.0.borrow_mut();
        Self::open(&mut k);
        match &mut *k {
            ClipboardKind::Local { primary, .. } => *primary = t.to_owned(),
            #[cfg(not(any(windows, target_os = "macos")))]
            ClipboardKind::System(c) => {
                use arboard::{LinuxClipboardKind, SetExtLinux};
                // Not every Wayland desktop lets apps do this, so failing is nothing unusual.
                if let Some(Err(e)) =
                    c.as_mut().map(|c| c.set().clipboard(LinuxClipboardKind::Primary).text(t.to_owned()))
                {
                    log::debug!("could not set the primary selection: {e}");
                }
            }
            #[cfg(any(windows, target_os = "macos"))]
            ClipboardKind::System(_) => {}
        }
    }
}

/// Everything outside of the app's own state: windows, focus, the clipboard, settings, timers
/// and background work. Every callback gets one.
///
/// ```
/// # use liquid_rust::*;
/// struct App { link: String, copied: bool }
///
/// fn copy(app: &mut App, cx: &mut Cx) {
///     cx.set_clipboard(&app.link);
///     app.copied = true;
///     cx.after(2.0, |app: &mut App, _| app.copied = false);
/// }
///
/// fn view(app: &App, _: &ViewCx) -> El<App> {
///     button(if app.copied { "Copied" } else { "Copy link" }).on_press(copy).el()
/// }
/// ```
pub struct Cx<'a> {
    pub(crate) core: &'a mut Core,
}
impl Cx<'_> {
    /// Asks the window to do something. The methods below are shorter.
    pub fn command(&mut self, c: Command) {
        self.core.commands.push(c);
    }
    /// Closes the window that the callback belongs to. For the main window,
    /// [`App::on_close`](crate::App::on_close) may object. What comes back from [`Cx::spawn`], a
    /// [`Cx::proxy`] or a dialog for files belongs to the main window as long as that is open.
    pub fn close_window(&mut self) {
        self.command(Command::CloseWindow);
    }
    /// Ends the app without asking [`App::on_close`](crate::App::on_close).
    pub fn quit(&mut self) {
        self.command(Command::Quit);
    }
    /// Opens a window registered with [`App::window`](crate::App::window), or brings
    /// it to the front.
    pub fn open_window(&mut self, name: impl Into<String>) {
        self.command(Command::OpenWindow(name.into()));
    }
    /// Opens an address in the browser, or in the app that the user has chosen for its scheme, such
    /// as `mailto:`.
    ///
    /// Addresses without a scheme are refused, as are those of files. If an address comes from
    /// somebody else, look at its scheme first: some apps do more than they should for a link.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App;
    /// # fn view(app: &App) -> impl View<App> {
    /// text("Read more on our website.").link(17..24, |_: &mut App, cx| cx.open_url("https://example.com"))
    /// # }
    /// ```
    pub fn open_url(&mut self, url: impl Into<String>) {
        let url = url.into();
        if crate::links::is_link(&url) {
            self.command(Command::OpenUrl(url));
        } else {
            self.core
                .mistake(format!("{url:?} does not open, because it is not an address such as https://example.com"));
        }
    }
    /// Shows a file or a folder in the Finder, the Explorer or the file manager of the desktop,
    /// for example after it was saved.
    pub fn reveal_file(&mut self, path: impl Into<PathBuf>) {
        self.command(Command::RevealFile(path.into()));
    }
    /// Changes what the title bar and the taskbar show for this window.
    pub fn set_title(&mut self, t: impl Into<String>) {
        self.command(Command::SetTitle(t.into()));
    }
    /// What the app has chosen, on top of what the system says.
    pub fn settings(&self) -> &Settings {
        &self.core.settings
    }
    /// Changes the appearance of all windows.
    pub fn update_settings(&mut self, f: impl FnOnce(&mut Settings)) {
        let mut s = self.core.settings.clone();
        f(&mut s);
        if s != self.core.settings {
            self.core.settings = s.clone();
            self.core.rebuild = true;
            self.core.frame = true;
            self.command(Command::Settings(s));
        }
    }
    /// Forces light or dark, or follows the system with `None`.
    pub fn set_appearance(&mut self, a: impl Into<Option<Appearance>>) {
        self.update_settings(|s| s.appearance = a.into());
    }
    /// Changes the colour of prominent controls and of what is selected, or goes back to blue
    /// with `None`.
    pub fn set_accent(&mut self, c: impl Into<Option<Color>>) {
        self.update_settings(|s| s.accent = c.into());
    }
    /// Draws everything larger or smaller, for commands such as "Zoom in". See
    /// [`Settings::zoom`](field@Settings::zoom).
    pub fn set_zoom(&mut self, zoom: impl Into<Option<f32>>) {
        self.update_settings(|s| s.zoom = zoom.into());
    }
    /// Turns the interface round whatever its language is, or follows the language with
    /// `None`. See [`View::direction`](crate::View::direction).
    pub fn set_direction(&mut self, d: impl Into<Option<LayoutDirection>>) {
        self.update_settings(|s| s.direction = d.into());
    }
    /// Changes the language of the interface, or follows the system with `None`. The
    /// language should be one of [`App::languages`](crate::App::languages).
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App;
    /// fn languages(cx: &ViewCx) -> El<App> {
    ///     let known = [("en", "English"), ("de", "Deutsch")].map(|(tag, name)| (Some(tag.to_owned()), name));
    ///     let all = [(None, "Like the system")].into_iter().chain(known);
    ///     picker(all, cx.settings.language.clone())
    ///         .on_change(|_: &mut App, tag, cx| cx.set_language(tag.as_deref()))
    ///         .el()
    /// }
    /// ```
    pub fn set_language<'a>(&mut self, tag: impl Into<Option<&'a str>>) {
        self.update_settings(|s| s.language = tag.into().map(str::to_owned));
    }
    /// The text in the clipboard, if there is any.
    pub fn clipboard(&mut self) -> Option<String> {
        self.core.clipboard.get()
    }
    /// Puts a text into the clipboard.
    pub fn set_clipboard(&mut self, t: impl Into<String>) {
        self.core.clipboard.set(t.into());
    }
    /// Moves keyboard focus to the element with this [`key`](crate::View::key).
    pub fn focus(&mut self, key: impl std::hash::Hash) {
        self.core.focus_key = Some(key_of(key));
        self.core.frame = true;
    }
    /// Lets screen readers say something that others can see and that the focus does not lead
    /// to, such as how many results a search has. Toasts, errors of fields and everything that
    /// changes under the focus are announced without it.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { found: usize }
    /// # fn search(app: &mut App, cx: &mut Cx) {
    /// cx.announce(format!("{} results", app.found));
    /// # }
    /// ```
    pub fn announce(&mut self, text: impl Into<String>) {
        self.core.announcement = (self.core.announcement.0 + 1, text.into());
        self.core.frame = true;
    }
    /// Runs `f` on the interface thread after a delay.
    ///
    /// # Panics
    ///
    /// If `S` is not the type of the app's state.
    #[track_caller]
    pub fn after<S: 'static>(&mut self, seconds: f64, f: impl FnOnce(&mut S, &mut Cx) + 'static) {
        self.core.expect_state::<S>();
        let run: LocalJob<S> = Box::new(f);
        self.core.timers.push(Timer { at: self.core.now + seconds, run: Box::new(run) });
        self.core.frame = true;
    }
    /// Runs `work` on another thread, then `done` with its result on this one. What `work`
    /// needs from the app has to be copied into it. Each call starts a thread, so do thousands
    /// of small things in one, which can report each by itself through a [`Cx::proxy`].
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { file: std::path::PathBuf, text: String, error: Option<String> }
    /// fn open(app: &mut App, cx: &mut Cx) {
    ///     let file = app.file.clone();
    ///     cx.spawn(move || std::fs::read_to_string(file), |app: &mut App, result, _| match result {
    ///         Ok(text) => app.text = text,
    ///         Err(e) => app.error = Some(e.to_string()),
    ///     });
    /// }
    /// ```
    ///
    /// # Panics
    ///
    /// If `S` is not the type of the app's state.
    #[track_caller]
    pub fn spawn<S: 'static, T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut S, T, &mut Cx) + Send + 'static,
    ) {
        let proxy = self.proxy::<S>();
        std::thread::spawn(move || {
            let v = work();
            proxy.update(move |s, cx| done(s, v, cx));
        });
    }
    /// A handle that can update the app from any thread, for connections, async runtimes and
    /// work that reports its progress. Name the type of the app's state: `cx.proxy::<App>()`.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { progress: f32 }
    /// fn export(_: &mut App, cx: &mut Cx) {
    ///     let app = cx.proxy::<App>();
    ///     std::thread::spawn(move || {
    ///         for page in 1..=20 {
    ///             // ...
    ///             app.update(move |app, _| app.progress = page as f32 / 20.0);
    ///         }
    ///     });
    /// }
    /// ```
    ///
    /// # Panics
    ///
    /// If `S` is not the type of the app's state.
    #[track_caller]
    pub fn proxy<S: 'static>(&self) -> Proxy<S> {
        self.core.expect_state::<S>().clone()
    }
}

pub(crate) type LocalJob<S> = Box<dyn FnOnce(&mut S, &mut Cx)>;
type Job<S> = Box<dyn FnOnce(&mut S, &mut Cx) + Send>;

/// Updates the app's state from another thread.
pub struct Proxy<S> {
    tx: Sender<Job<S>>,
    /// Whether the interface has been woken and has not looked yet. Waking it for each of many
    /// updates would leave it no time for anything else.
    woken: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
}
impl<S> Clone for Proxy<S> {
    fn clone(&self) -> Self {
        Proxy { tx: self.tx.clone(), woken: self.woken.clone(), wake: self.wake.clone() }
    }
}
impl<S> std::fmt::Debug for Proxy<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Proxy").finish_non_exhaustive()
    }
}
impl<S> Proxy<S> {
    pub(crate) fn new(wake: Arc<dyn Fn() + Send + Sync>) -> (Self, Jobs<S>) {
        let (tx, rx) = channel();
        let woken = Arc::new(AtomicBool::new(false));
        (Proxy { tx, woken: woken.clone(), wake }, Jobs { rx, woken })
    }
    /// Queues `f` to run on the interface thread. Does nothing if the app has quit.
    pub fn update(&self, f: impl FnOnce(&mut S, &mut Cx) + Send + 'static) {
        if self.tx.send(Box::new(f)).is_ok() && !self.woken.swap(true, Ordering::SeqCst) {
            (self.wake)();
        }
    }
}

/// The updates that arrive from [proxies](Proxy).
pub(crate) struct Jobs<S> {
    rx: Receiver<Job<S>>,
    woken: Arc<AtomicBool>,
}
impl<S> Jobs<S> {
    pub fn next(&self) -> Option<Job<S>> {
        let next = || self.rx.try_recv().ok();
        next().or_else(|| {
            // What was sent since then did not wake anybody.
            self.woken.store(false, Ordering::SeqCst);
            next()
        })
    }
    /// Waits for the next one.
    pub fn wait(&self, patience: Duration) -> Result<Job<S>, RecvTimeoutError> {
        self.rx.recv_timeout(patience)
    }
}

/// Raw input from the host, for [`Harness::input`](crate::Harness::input). Positions are in
/// window coordinates.
#[allow(missing_docs)]
#[derive(Clone, Debug)]
pub enum Input {
    PointerMoved(crate::Point),
    PointerLeft,
    PointerButton { button: crate::PointerButton, pressed: bool },
    Wheel { delta: crate::Point, precise: bool, phase: crate::WheelPhase },
    Pinch(f32),
    Touch { id: u64, phase: TouchPhase, pos: crate::Point },
    Key { event: crate::KeyEvent, pressed: bool },
    Modifiers(crate::Modifiers),
    Ime(crate::ImeEvent),
    WindowActive(bool),
    Maximized(bool),
    Resized { size: Size, scale: f32 },
    System(SystemSettings),
    FilesHovered(Vec<PathBuf>),
    FilesDropped(Vec<PathBuf>),
    Access(accesskit::ActionRequest),
}
/// What a finger does. `Cancel` means that the system has taken it over.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
    Cancel,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zoom_of_an_app_adds_to_that_of_the_system() {
        let zoom = |own: Option<f32>, text_scale| Settings { zoom: own, ..Default::default() }.zoom(text_scale);
        assert_eq!((zoom(None, 1.0), zoom(None, 1.5), zoom(Some(2.0), 1.25)), (1.0, 1.5, 2.5));
        assert_eq!((zoom(Some(0.0), 1.0), zoom(Some(9.0), 2.0), zoom(Some(f32::NAN), 1.0)), (0.5, 4.0, 1.0));
    }
}
