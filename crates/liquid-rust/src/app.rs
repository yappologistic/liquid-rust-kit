//! The native window shell for macOS, Windows and Linux.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::PhysicalKey;
use winit::monitor::MonitorHandle;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{Fullscreen, ResizeDirection, Window, WindowId};

use crate::core::{Clipboard, Command, Cx, Input, Jobs, Proxy, TouchPhase, mistake};
use crate::event::{ImeEvent, Key, KeyEvent, Modifiers, PointerButton, WheelPhase};
use crate::places::{Place, Places};
use crate::ui::{self, Ui, ViewCx, ViewFn};
use crate::wheel::{self, Strokes};
use crate::{
    Appearance, Color, Edge, Gpu, GpuError, Image, Point, Rect, Renderer, Settings, Size, SystemSettings, TextSystem,
    View, WindowSurface, pt,
};
use liquid_render::wgpu;

/// Who draws the title bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TitleBar {
    /// The operating system.
    #[default]
    System,
    /// The app. Content reaches the top of the window. On macOS the standard window
    /// buttons stay in place; elsewhere the app provides its own.
    Integrated,
}

/// What shows through where the app draws nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backdrop {
    /// The theme's background colour.
    #[default]
    Solid,
    /// The blurred desktop, where the system supports it: vibrancy on macOS, Mica or
    /// Acrylic on Windows, and compositor blur on some Linux desktops. Falls back to
    /// a translucent background.
    Blurred,
    /// Nothing at all.
    Transparent,
}

/// How a window starts out, for [`App::window`] and [`App::options`].
///
/// ```
/// # use liquid_rust::*;
/// let settings = WindowOptions { title: "Settings".into(), size: size(480.0, 360.0), ..Default::default() };
/// ```
#[derive(Clone, Debug)]
pub struct WindowOptions {
    /// What the title bar and the taskbar show.
    pub title: String,
    /// In logical pixels, without the system's title bar. 960 by 640 unless you say so.
    pub size: Size,
    /// The user cannot make it smaller than this.
    pub min_size: Size,
    /// Whether the user can change the size.
    pub resizable: bool,
    /// Who draws the title bar.
    pub title_bar: TitleBar,
    /// What shows through where the app draws nothing.
    pub backdrop: Backdrop,
}
impl Default for WindowOptions {
    fn default() -> Self {
        WindowOptions {
            title: "App".into(),
            size: Size::new(960.0, 640.0),
            min_size: Size::new(320.0, 240.0),
            resizable: true,
            title_bar: TitleBar::System,
            backdrop: Backdrop::Solid,
        }
    }
}

impl WindowOptions {
    /// Whether anything behind the window may show through.
    fn see_through(&self) -> bool {
        // On Linux nobody else rounds the corners of a window without decorations.
        let rounds = !cfg!(any(windows, target_os = "macos")) && self.title_bar == TitleBar::Integrated;
        self.backdrop != Backdrop::Solid || rounds
    }
}

/// What the system knows the app by.
#[derive(Default)]
struct Identity {
    id: Option<String>,
    icon: Option<Image>,
}
impl Identity {
    fn apply(&self, a: winit::window::WindowAttributes) -> winit::window::WindowAttributes {
        let icon = self.icon.as_ref().and_then(|i| {
            let s = i.size();
            winit::window::Icon::from_rgba(i.rgba().to_vec(), s.w as u32, s.h as u32).ok()
        });
        #[cfg(windows)]
        let a = winit::platform::windows::WindowAttributesExtWindows::with_taskbar_icon(a, icon.clone());
        #[cfg(not(any(windows, target_os = "macos")))]
        let a = match &self.id {
            // Wayland uses the same value.
            Some(id) => winit::platform::x11::WindowAttributesExtX11::with_name(a, id, id),
            None => a,
        };
        a.with_window_icon(icon)
    }
}

type Start<S> = Box<dyn FnOnce(&mut S, &mut Cx)>;
type MayClose<S> = Rc<dyn Fn(&mut S, &mut Cx) -> bool>;
type Quit<S> = Box<dyn FnOnce(&mut S)>;

/// An application: its state, and the windows that show it.
///
/// ```no_run
/// use liquid_rust::*;
///
/// App::new(0, |count: &i32, _| {
///     button(format!("Pressed {count} times")).on_press(|c, _| *c += 1).center()
/// })
/// .title("Counter")
/// .run()
/// .unwrap();
/// ```
#[must_use = "the app starts with `.run()`"]
pub struct App<S: 'static> {
    state: S,
    main: (ViewFn<S>, WindowOptions),
    others: HashMap<String, (ViewFn<S>, WindowOptions)>,
    settings: Settings,
    identity: Identity,
    fonts: Vec<Vec<u8>>,
    start: Option<Start<S>>,
    may_close: Option<MayClose<S>>,
    quit: Option<Quit<S>>,
    places: Option<PathBuf>,
}

/// Why an app could not run.
pub enum AppError {
    /// The window system is not available.
    EventLoop(winit::error::EventLoopError),
    /// A window could not be opened.
    Window(String),
    /// Nothing can be drawn on this computer.
    Gpu(GpuError),
}
/// The same as `Display`, because this is what people see when `main` returns the error.
impl std::fmt::Debug for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}
impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::EventLoop(e) => {
                // It begins with a line of code in `winit`, which helps nobody.
                let e = e.to_string();
                write!(f, "could not connect to the window system: {}", e.rsplit(": ").next().unwrap_or(&e))
            }
            AppError::Window(e) => write!(f, "could not open a window: {e}"),
            AppError::Gpu(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for AppError {}

impl<S: 'static> App<S> {
    /// An app with its state, and the function that describes the interface for it.
    pub fn new<V: View<S>>(state: S, view: impl Fn(&S, &ViewCx) -> V + 'static) -> Self {
        App {
            state,
            main: (ui::erase(view), WindowOptions::default()),
            others: HashMap::new(),
            settings: Settings::default(),
            identity: Identity::default(),
            fonts: Vec::new(),
            start: None,
            may_close: None,
            quit: None,
            places: None,
        }
    }
    /// What the title bar and the taskbar show.
    pub fn title(mut self, t: impl Into<String>) -> Self {
        self.main.1.title = t.into();
        self
    }
    /// Shown in title bars and the taskbar on Windows and X11. Square, ideally 256 pixels.
    /// macOS and Wayland take the icon from the app's bundle or desktop file instead.
    pub fn icon(mut self, i: Image) -> Self {
        self.identity.icon = Some(i);
        self
    }
    /// A name like `org.example.Notes`. On Linux it has to be the name of the app's
    /// `.desktop` file, for the desktop to know which windows belong to it.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.identity.id = Some(id.into());
        self
    }
    /// How large the window is at first, in logical pixels.
    pub fn size(mut self, w: f32, h: f32) -> Self {
        self.main.1.size = Size::new(w, h);
        self
    }
    /// The user cannot make the window smaller than this.
    pub fn min_size(mut self, w: f32, h: f32) -> Self {
        self.main.1.min_size = Size::new(w, h);
        self
    }
    /// Lets the app draw its own title bar.
    pub fn integrated_title_bar(mut self) -> Self {
        self.main.1.title_bar = TitleBar::Integrated;
        self
    }
    /// What shows through where the app draws nothing, such as the blurred desktop.
    pub fn backdrop(mut self, b: Backdrop) -> Self {
        self.main.1.backdrop = b;
        self
    }
    /// All options of the main window at once.
    pub fn options(mut self, o: WindowOptions) -> Self {
        self.main.1 = o;
        self
    }
    /// Registers another window, to be shown with [`Cx::open_window`]. All windows show the
    /// same state, each with a view function of its own.
    ///
    /// ```no_run
    /// # use liquid_rust::*;
    /// # struct Notes;
    /// # fn settings(_: &Notes, _: &ViewCx) -> El<Notes> { spacer() }
    /// fn view(_: &Notes, _: &ViewCx) -> El<Notes> {
    ///     button("Settings").shortcut("cmd+,", |_: &mut Notes, cx| cx.open_window("settings"))
    /// }
    ///
    /// App::new(Notes, view).window("settings", WindowOptions::default(), settings)
    /// # ;
    /// ```
    pub fn window<V: View<S>>(
        mut self,
        name: impl Into<String>,
        options: WindowOptions,
        view: impl Fn(&S, &ViewCx) -> V + 'static,
    ) -> Self {
        self.others.insert(name.into(), (ui::erase(view), options));
        self
    }
    /// What the app starts out with. See [`Cx::update_settings`](crate::Cx::update_settings)
    /// to change it later.
    pub fn settings(mut self, s: Settings) -> Self {
        self.settings = s;
        self
    }
    /// The colour of prominent controls and of what is selected, in place of blue.
    pub fn accent(mut self, c: Color) -> Self {
        self.settings.accent = Some(c);
        self
    }
    /// The languages in which the app has its own text, such as `["en", "de", "pt-BR"]`. Of
    /// these, the one is used that the user reads best, by the settings of the system, and the
    /// first one if there is none. [`Cx::set_language`] lets users choose another one.
    ///
    /// The components then speak the same language, and in Arabic, Hebrew and the like the
    /// interface runs from right to left. An app that says nothing here stays in English.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// fn view(_: &(), cx: &ViewCx) -> El<()> {
    ///     text(match cx.locale.language() {
    ///         "de" => "Guten Tag",
    ///         "ar" => "مرحبًا",
    ///         _ => "Hello",
    ///     })
    ///     .el()
    /// }
    /// # let app =
    /// App::new((), view).languages(["en", "de", "ar"]);
    /// ```
    pub fn languages(mut self, tags: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.settings.languages = tags.into_iter().map(Into::into).collect();
        self
    }
    /// Which way the interface runs, whatever its language is. Only for apps in a language
    /// that the toolkit does not know: otherwise [`App::languages`] sees to it.
    pub fn direction(mut self, d: impl Into<Option<crate::LayoutDirection>>) -> Self {
        self.settings.direction = d.into();
        self
    }
    /// Makes a font file available through [`FontFace::Named`](crate::FontFace).
    pub fn font(mut self, data: Vec<u8>) -> Self {
        self.fonts.push(data);
        self
    }
    /// Runs once before the first frame, for example to start background work.
    pub fn on_start(mut self, f: impl FnOnce(&mut S, &mut Cx) + 'static) -> Self {
        self.start = Some(Box::new(f));
        self
    }
    /// Runs when the user wants to close the main window, or to quit with the menu of the app on
    /// macOS, and says whether that may happen. An app with unsaved changes can return `false`
    /// and ask first. Other windows close without asking, and so do [`Cx::quit`] and *Quit* in
    /// the Dock of macOS: [`on_quit`](App::on_quit) runs in every case.
    ///
    /// ```no_run
    /// # use liquid_rust::*;
    /// # struct Notes { unsaved: bool, asking: bool }
    /// # impl Notes { fn save(&mut self) {} }
    /// # fn editor(_: &Notes) -> El<Notes> { spacer() }
    /// # let notes = Notes { unsaved: false, asking: false };
    /// fn view(app: &Notes, _: &ViewCx) -> El<Notes> {
    ///     editor(app).alert(app.asking, |app: &mut Notes, _| app.asking = false, || {
    ///         dialog("Save your changes?")
    ///             .destructive_action("Discard", |_: &mut Notes, cx| cx.quit())
    ///             .cancel("Cancel")
    ///             .action("Save", |app: &mut Notes, cx| {
    ///                 app.save();
    ///                 cx.quit();
    ///             })
    ///     })
    /// }
    ///
    /// App::new(notes, view).on_close(|app, _| {
    ///     app.asking = app.unsaved;
    ///     !app.unsaved
    /// })
    /// # ;
    /// ```
    pub fn on_close(mut self, f: impl Fn(&mut S, &mut Cx) -> bool + 'static) -> Self {
        self.may_close = Some(Rc::new(f));
        self
    }
    /// Runs last, whether the last window was closed or the app was told to quit, also from
    /// the menu of macOS. This is the time to save what is not saved yet. Keep it short.
    /// Nothing runs when the system kills the app, so save what is precious earlier.
    pub fn on_quit(mut self, f: impl FnOnce(&mut S) + 'static) -> Self {
        self.quit = Some(Box::new(f));
        self
    }
    /// Opens windows where they were when the app was last used, as large as they were. The
    /// places are kept in `file`. On Wayland, only the size can be kept.
    ///
    /// ```no_run
    /// # use liquid_rust::*;
    /// # fn view(_: &(), _: &ViewCx) -> El<()> { spacer() }
    /// App::new((), view).remember_windows(data_folder("org.example.Notes").join("windows"))
    /// # ;
    /// ```
    pub fn remember_windows(mut self, file: impl Into<PathBuf>) -> Self {
        self.places = Some(file.into());
        self
    }
    /// Shows the main window and runs until the last window is closed.
    ///
    /// For smoke tests, set the environment variable `LIQUID_EXIT_AFTER` to a number of
    /// seconds. The app then quits by itself, with an error if it could not show anything.
    pub fn run(self) -> Result<(), AppError> {
        let fonts = self.fonts;
        // The two things that take longest at the start do not wait for each other, nor for
        // the window system.
        let text = std::thread::spawn(move || {
            let mut text = TextSystem::new();
            for f in fonts {
                if text.register_font(f).is_empty() {
                    log::warn!("a font passed to App::font could not be read");
                }
            }
            text
        });
        let mut event_loop = EventLoop::<UserEvent>::with_user_event();
        #[cfg(windows)]
        crate::windows::listen(&mut event_loop);
        // The app has its own, which say what this one does in the language of the app.
        #[cfg(target_os = "macos")]
        winit::platform::macos::EventLoopBuilderExtMacOS::with_default_menu(&mut event_loop, false);
        let event_loop = event_loop.build().map_err(AppError::EventLoop)?;
        let display = event_loop.owned_display_handle();
        let card = cfg!(target_os = "linux").then(|| std::thread::spawn(|| open_card(display)));
        let wake = event_loop.create_proxy();
        let (proxy, jobs) = Proxy::new(Arc::new({
            let wake = wake.clone();
            move || drop(wake.send_event(UserEvent::Wake))
        }));
        let (news, system_news) = channel();
        let system = watch_system(news, wake.clone());
        let mut shell = Shell {
            system,
            system_news,
            state: self.state,
            main: self.main,
            others: self.others,
            settings: self.settings,
            identity: self.identity,
            start: self.start,
            may_close: self.may_close,
            quit: self.quit,
            places: self.places.map(Places::read),
            windows: HashMap::new(),
            gpu: None,
            card,
            without_gpu: None,
            loading: Some(text),
            text: None,
            clipboard: Clipboard::system(),
            proxy,
            jobs,
            more_jobs: false,
            wake,
            epoch: Instant::now(),
            turn: Turn::default(),
            error: None,
            frames: 0,
            #[cfg(not(any(windows, target_os = "macos")))]
            x11: None,
            #[cfg(target_os = "macos")]
            menus: None,
            #[cfg(not(any(windows, target_os = "macos")))]
            buttons: Default::default(),
            #[cfg(not(any(windows, target_os = "macos")))]
            wayland: None,
            composited: true,
            margins: false,
            exit_after: std::env::var("LIQUID_EXIT_AFTER").ok().and_then(|s| s.parse().ok()),
        };
        event_loop.run_app(&mut shell).map_err(AppError::EventLoop)?;
        shell.error.map_or(Ok(()), Err)
    }
}

/// How many seconds updates from other threads may take before windows are drawn and the user
/// is listened to again.
const JOB_TIME: f64 = 0.008;

enum UserEvent {
    Wake,
    /// Something about the window manager, the compositor or the place of a window.
    #[cfg(not(any(windows, target_os = "macos")))]
    Surroundings,
    /// An item in the bar at the top of the screen was chosen.
    #[cfg(target_os = "macos")]
    Menu(isize),
    Access(accesskit_winit::Event),
}
impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        UserEvent::Access(e)
    }
}

struct Win<S: 'static> {
    /// `None` only while the graphics device is being replaced. Must be dropped before
    /// the window.
    graphics: Option<(WindowSurface, Renderer)>,
    /// Around windows without decorations. Must be dropped before the window, too.
    #[cfg(not(any(windows, target_os = "macos")))]
    shadow: Option<crate::wayland::Shadow>,
    /// When to try again after a frame could not be shown.
    retry: Option<f64>,
    /// Since when the system owes a chance to draw. It may never come for a window that
    /// cannot be seen.
    asked: Option<f64>,
    access: accesskit_winit::Adapter,
    access_active: bool,
    ui: Ui<S>,
    name: Option<String>,
    options: WindowOptions,
    /// Where it was before it was maximised.
    place: Option<Place>,
    title: String,
    /// How much larger than usual everything is.
    zoom: f64,
    ime_area: Option<Rect>,
    cursor: crate::Cursor,
    mods: Modifiers,
    touches: usize,
    strokes: Strokes,
    comeback: Comeback,
    /// Files that are over the window, and those that were let go. They come one by one.
    hovered_files: Vec<PathBuf>,
    dropped_files: Vec<PathBuf>,
    shown: bool,
    /// Whether the system has said that nothing of the window can be seen, because it is
    /// covered or because it is away: minimised or on another desktop.
    covered: bool,
    away: bool,
    /// Whether this frame has been put off once to look for newer input.
    waited: bool,
    /// Whether the shadow has room around the content. See [`MARGIN`].
    has_margin: bool,
    /// The window manager still has to give back the size from before.
    #[cfg(not(any(windows, target_os = "macos")))]
    was_fullscreen: bool,
    /// The part of the window that takes input, if it is not all of it.
    #[cfg(not(any(windows, target_os = "macos")))]
    input_area: Option<[u32; 4]>,
    window: Arc<Window>,
}

/// Notices a pointer that comes back to the very place where it was when it left. On Windows, winit
/// only says that it is there again, but not where, as nothing has moved. This happens whenever
/// something lies over the window for a while, such as a dialog for files that is closed with the
/// keyboard, and clicks would then hit nothing until the pointer moves.
#[derive(Default)]
struct Comeback {
    last: Option<PhysicalPosition<f64>>,
    left: bool,
    entered: bool,
}
impl Comeback {
    /// Takes note of an event. Returns where the pointer is if the interface has to know that first.
    fn before(&mut self, e: &WindowEvent) -> Option<PhysicalPosition<f64>> {
        const SILENT: bool = cfg!(any(windows, test));
        match e {
            WindowEvent::CursorMoved { position, .. } => {
                *self = Comeback { last: Some(*position), ..Default::default() };
                return None;
            }
            WindowEvent::CursorLeft { .. } => (self.left, self.entered) = (true, false),
            WindowEvent::CursorEntered { .. } => {
                self.entered = SILENT;
                return None;
            }
            // Nobody can click where the pointer is not.
            WindowEvent::MouseInput { .. } => self.entered |= SILENT && self.left,
            _ => {}
        }
        self.take()
    }
    fn take(&mut self) -> Option<PhysicalPosition<f64>> {
        self.left &= !self.entered;
        std::mem::take(&mut self.entered).then_some(self.last).flatten()
    }
}

/// Room that the shadow of a window needs on each side, in logical pixels. The window is that
/// much larger than what the app knows of, and its positions are off by as much. This is only
/// so on X11, and only if the window manager can be told.
const MARGIN: f64 = 40.0;

fn margin_px(has: bool, scale: f64) -> u32 {
    if has { (MARGIN * scale).round() as u32 } else { 0 }
}

/// Seconds to wait for the system to let a window draw.
const PATIENCE: f64 = 0.25;
/// Seconds to wait for a new graphics device, for example while its driver is updated.
const REPLACE_WITHIN: f64 = 30.0;

impl<S: 'static> Win<S> {
    /// Device pixels for each pixel of the interface.
    fn scale(&self) -> f64 {
        self.window.scale_factor() * self.zoom
    }
    fn margin(&self) -> u32 {
        margin_px(self.has_margin, self.scale())
    }
    /// Keeps the user from making the window too small.
    fn set_least_size(&self) {
        if self.options.resizable {
            let screen = self.window.current_monitor().map(|m| m.size().to_logical(m.scale_factor()));
            let least = zoomed(self.options.min_size, self.zoom, screen);
            let around = if self.has_margin { MARGIN * self.zoom } else { 0.0 };
            self.window.set_min_inner_size(Some(with_margin(least, around as f32)));
        }
    }
    /// A point of the interface as the system counts, from the corner of the window with its
    /// margin.
    fn on_system(&self, p: Point) -> LogicalPosition<f32> {
        let (m, k) = (self.ui.core.margin, self.zoom as f32);
        LogicalPosition::new((p.x + m) * k, (p.y + m) * k)
    }
    /// The size of what the app draws, in device pixels.
    fn content(&self) -> PhysicalSize<u32> {
        let (px, m) = (self.window.inner_size(), 2 * self.margin());
        PhysicalSize::new(px.width.saturating_sub(m).max(1), px.height.saturating_sub(m).max(1))
    }
    /// Keeps where the window is, as long as it has a place of its own.
    fn note_place(&mut self) {
        if self.window.is_maximized() || self.window.fullscreen().is_some() || self.window.is_minimized() == Some(true)
        {
            return;
        }
        let m = self.margin() as i32;
        let at = self.window.outer_position().ok().map(|p| (p.x + m, p.y + m));
        let size = self.content().to_logical::<f32>(self.window.scale_factor());
        self.place = Some(Place { at, size: Size::new(size.width, size.height), maximized: false });
    }
    fn hidden(&self) -> bool {
        self.covered || self.away
    }
    /// Stops drawing a window that cannot be seen, or starts again.
    fn set_hidden(&mut self, covered: bool, away: bool) {
        let before = self.hidden();
        (self.covered, self.away) = (covered, away);
        if self.hidden() == before {
            return;
        }
        if let Some((surface, renderer)) = &mut self.graphics {
            surface.forget_frame();
            if !before {
                renderer.release();
            }
        }
        if before {
            self.window.request_redraw();
        }
    }
    fn next_wake(&self) -> Option<f64> {
        let t = self.ui.next_wake().into_iter().chain(self.retry).reduce(f64::min)?;
        // Without a pause the event loop would spin until the window can be seen again.
        Some(self.asked.map_or(t, |a| t.max(a + PATIENCE)))
    }
}

/// Tells how long events may have been waiting. The system does not say when they happened.
#[derive(Default)]
struct Turn {
    began: f64,
    ended: f64,
    /// Those of this turn, in seconds.
    waited: f64,
}
impl Turn {
    /// All events that are there are handled in one turn. If the next one follows at once, its
    /// events may have come at any time during the last one, which was as long as a frame.
    fn begin(&mut self, now: f64) {
        self.waited = if now - self.ended < 0.002 { now - self.began } else { 0.0 };
        self.began = now;
    }
}

/// The bar at the top of the screen, and whose menus it shows.
#[cfg(target_os = "macos")]
struct SystemMenus {
    bar: crate::macos::MenuBar,
    /// The window that is in use, or was the last one to be.
    front: Option<WindowId>,
    /// Whether one is in use now.
    active: bool,
    /// The window that knows the app's own items.
    owner: Option<WindowId>,
}

struct Shell<S: 'static> {
    state: S,
    main: (ViewFn<S>, WindowOptions),
    others: HashMap<String, (ViewFn<S>, WindowOptions)>,
    settings: Settings,
    identity: Identity,
    start: Option<Start<S>>,
    may_close: Option<MayClose<S>>,
    quit: Option<Quit<S>>,
    places: Option<Places>,
    windows: HashMap<WindowId, Win<S>>,
    gpu: Option<Gpu>,
    /// A graphics card that is being opened for the first window.
    card: Option<JoinHandle<Option<Gpu>>>,
    /// Since when there has been no graphics device, after one was lost.
    without_gpu: Option<f64>,
    /// Fonts that are still being read, until the first window needs them.
    loading: Option<JoinHandle<TextSystem>>,
    text: Option<Rc<RefCell<TextSystem>>>,
    system: SystemSettings,
    /// New system settings on Linux. Elsewhere they are read when needed.
    system_news: Receiver<SystemSettings>,
    clipboard: Clipboard,
    proxy: Proxy<S>,
    jobs: Jobs<S>,
    /// Whether there were more of them than there was time for.
    more_jobs: bool,
    wake: EventLoopProxy<UserEvent>,
    epoch: Instant,
    turn: Turn,
    error: Option<AppError>,
    /// How many frames have been shown.
    frames: u64,
    exit_after: Option<f64>,
    #[cfg(target_os = "macos")]
    menus: Option<SystemMenus>,
    #[cfg(not(any(windows, target_os = "macos")))]
    x11: Option<crate::x11::X11>,
    #[cfg(not(any(windows, target_os = "macos")))]
    buttons: wheel::Buttons,
    #[cfg(not(any(windows, target_os = "macos")))]
    wayland: Option<crate::wayland::Wayland>,
    /// Whether what is behind a window can show through, as far as is known.
    composited: bool,
    /// Whether windows can have a margin for their shadow.
    margins: bool,
}

impl<S: 'static> Shell<S> {
    fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    fn text(&mut self) -> Rc<RefCell<TextSystem>> {
        let read = || {
            let text = self.loading.take().and_then(|t| t.join().ok()).unwrap_or_default();
            Rc::new(RefCell::new(text))
        };
        self.text.get_or_insert_with(read).clone()
    }

    fn open(&mut self, el: &ActiveEventLoop, name: Option<String>) -> Result<(), AppError> {
        if let Some(w) = self.windows.values().find(|w| w.name == name) {
            w.window.set_minimized(false);
            w.window.focus_window();
            return Ok(());
        }
        let (view, mut options) = match &name {
            None => self.main.clone(),
            Some(n) => match self.others.get(n) {
                Some(w) => w.clone(),
                None => {
                    let known: Vec<_> = self.others.keys().collect();
                    mistake(&format!("App::window has registered no window as {n:?}, only {known:?}"));
                    return Ok(());
                }
            },
        };
        let place = self.places.as_ref().and_then(|p| p.get(name.as_deref().unwrap_or_default()));
        if let Some(p) = place.filter(|_| options.resizable) {
            options.size = p.size;
        }
        let transparent = options.see_through();
        self.look_around(el);
        let mut has_margin = self.margins && options.title_bar == TitleBar::Integrated && {
            let (text, proxy, clipboard) = (self.text(), self.proxy.clone(), self.clipboard.clone());
            Ui::new(view.clone(), text, proxy, clipboard).brings_frame(&self.state)
        };
        let around = if has_margin { MARGIN as f32 } else { 0.0 };
        let mut attrs = Window::default_attributes()
            .with_title(options.title.clone())
            .with_min_inner_size(with_margin(options.min_size, around))
            .with_resizable(options.resizable)
            .with_transparent(transparent)
            .with_blur(options.backdrop == Backdrop::Blurred)
            // Shown after the first frame, so that it never flashes empty.
            .with_visible(false);
        let home = place.and_then(|p| home(el, &p));
        let screen = home.clone().or_else(|| el.primary_monitor()).or_else(|| el.available_monitors().next());
        let (size, at) = in_the_middle(screen.as_ref(), options.size, options.min_size, around);
        attrs = attrs.with_inner_size(size);
        if let Some(at) = at {
            attrs = attrs.with_position(at);
        }
        if let Some(p) = place {
            attrs = back_in(attrs, home.as_ref(), &p, around);
        }
        if options.title_bar == TitleBar::Integrated {
            attrs = integrated(attrs, options.backdrop);
        }
        attrs = self.identity.apply(material(attrs, options.backdrop));
        let window = Arc::new(el.create_window(attrs).map_err(|e| AppError::Window(e.to_string()))?);
        #[cfg(target_os = "macos")]
        if options.title_bar == TitleBar::Integrated {
            tall_title_bar(&window, true);
        }
        let access = accesskit_winit::Adapter::with_event_loop_proxy(el, &window, self.wake.clone());

        let graphics = self.graphics(el, &window, transparent)?;
        if has_margin && !graphics.0.is_transparent() {
            has_margin = false;
            window.set_min_inner_size(Some(with_margin(options.min_size, 0.0)));
            let _ = window.request_inner_size(with_margin(options.size, 0.0));
        }

        let mut ui = Ui::new(view, self.text(), self.proxy.clone(), self.clipboard.clone());
        ui.apply_settings(self.settings.clone());
        if self.windows.is_empty() {
            // A window that starts light and then turns dark is worse than a short wait.
            // By now the answer has normally arrived.
            self.system =
                self.system_news.recv_timeout(Duration::from_millis(100)).unwrap_or_else(|_| self.system.clone());
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.system = crate::system::read(appearance(window.theme()));
        }
        ui.core.system = self.system.clone();
        ui.core.system_menus = cfg!(target_os = "macos");
        let zoom = self.zoom(el);
        if zoom != 1.0 {
            // Only now is it known how much room the app needs. The size of a window that was
            // open before has the zoom in it, but the zoom may have grown since.
            let around = if has_margin { MARGIN * zoom } else { 0.0 };
            let room = screen.as_ref().map(|m| m.size().to_logical(m.scale_factor()));
            let least = zoomed(options.min_size, zoom, room);
            let size = match place.filter(|_| options.resizable) {
                Some(p) => Size::new(p.size.w.max(least.w), p.size.h.max(least.h)),
                None => zoomed(options.size, zoom, None),
            };
            let (size, at) = in_the_middle(screen.as_ref(), size, least, around as f32);
            if !place.is_some_and(|p| p.maximized) {
                let _ = window.request_inner_size(size);
            }
            if let (Some(p), Some(h)) = (place.and_then(|p| p.at), &home) {
                window.set_outer_position(without_margin(p, around, h));
            } else if let Some(at) = at {
                window.set_outer_position(at);
            }
        }
        // Windows rounds the corners of all other windows by itself.
        let rounds = !cfg!(windows) || options.backdrop == Backdrop::Transparent;
        ui.core.round_corners = rounds && graphics.0.is_transparent() && self.composited;
        if options.backdrop == Backdrop::Blurred {
            // Without blur, a clearly visible desktop makes text hard to read, and on Linux
            // there is no way to know.
            ui.core.frame_opacity = if cfg!(target_os = "linux") { 0.88 } else { 0.66 };
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        let shadow = {
            let wayland = self.wayland.as_ref().filter(|_| options.title_bar == TitleBar::Integrated);
            let shadow = wayland.and_then(|w| w.shadow(&window));
            ui.core.shadowed = shadow.is_some();
            shadow
        };
        let id = window.id();
        self.windows.insert(
            id,
            Win {
                graphics: Some(graphics),
                #[cfg(not(any(windows, target_os = "macos")))]
                shadow,
                retry: None,
                asked: None,
                access,
                access_active: false,
                ui,
                name,
                place: None,
                title: options.title.clone(),
                options,
                zoom,
                ime_area: None,
                cursor: Default::default(),
                mods: Modifiers::NONE,
                touches: 0,
                strokes: Strokes::default(),
                comeback: Comeback::default(),
                hovered_files: Vec::new(),
                dropped_files: Vec::new(),
                shown: false,
                covered: false,
                away: false,
                waited: false,
                has_margin,
                #[cfg(not(any(windows, target_os = "macos")))]
                was_fullscreen: false,
                #[cfg(not(any(windows, target_os = "macos")))]
                input_area: None,
                window,
            },
        );
        #[cfg(not(any(windows, target_os = "macos")))]
        if let (Some(x), Some(w)) = (&self.x11, self.windows.get(&id)) {
            x.watch(&w.window);
            if has_margin {
                x.set_margin(&w.window, Some(w.margin()));
            }
        }
        if let Some(w) = self.windows.get(&id).filter(|w| w.zoom != 1.0) {
            w.set_least_size();
        }
        self.resized(id);
        if let (Some(f), Some(w)) = (self.start.take(), self.windows.get_mut(&id)) {
            let state = &mut self.state;
            w.ui.with_cx(self.epoch.elapsed().as_secs_f64(), |cx| f(state, cx));
            w.ui.invalidate();
        }
        // Drawn right here, because hidden windows are never asked to draw on Windows.
        self.redraw(el, id);
        Ok(())
    }

    /// Prepares drawing to a window. The first call opens the graphics device.
    fn graphics(
        &mut self,
        el: &ActiveEventLoop,
        window: &Arc<Window>,
        transparent: bool,
    ) -> Result<(WindowSurface, Renderer), AppError> {
        let surface_of =
            |i: &wgpu::Instance| i.create_surface(window.clone()).map_err(|e| AppError::Window(e.to_string()));
        let (gpu, surface) = match &self.gpu {
            Some(g) => (g.clone(), surface_of(&g.instance)?),
            None => {
                let card = self.card.take().and_then(|t| t.join().ok()).flatten();
                let card = card.and_then(|g| surface_of(&g.instance).ok().map(|s| (g, s)));
                // The first card may not be the one that the display is connected to.
                let (gpu, surface) = match card.filter(|(g, s)| g.can_present(s)) {
                    Some(c) => c,
                    None => {
                        let mut windows = std::iter::once(&self.main).chain(self.others.values());
                        let see_through = windows.any(|(_, o)| o.see_through());
                        let instance = instance(el.owned_display_handle(), see_through, wgpu::Backends::all());
                        let surface = surface_of(&instance)?;
                        (Gpu::new(instance, Some(&surface)).map_err(AppError::Gpu)?, surface)
                    }
                };
                (self.gpu.insert(gpu).clone(), surface)
            }
        };
        let renderer = Renderer::new(&gpu);
        let px = window.inner_size();
        let surface =
            WindowSurface::new(&gpu, &renderer, surface, px.width, px.height, transparent).map_err(AppError::Gpu)?;
        Ok((surface, renderer))
    }

    /// Finds out what the window system can do.
    fn look_around(&mut self, el: &ActiveEventLoop) {
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            use winit::platform::x11::ActiveEventLoopExtX11;
            if !el.is_x11() {
                if self.windows.is_empty() {
                    self.wayland = crate::wayland::Wayland::open(el);
                }
                return;
            }
            if self.x11.is_none() {
                let wake = self.wake.clone();
                self.x11 = crate::x11::X11::open(move || wake.send_event(UserEvent::Surroundings).is_ok());
            }
            if let Some(x) = &self.x11 {
                self.composited = x.has_compositor();
                self.margins = self.composited && x.knows_margins();
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        let _ = el;
    }

    /// Tells a window's interface how large it is, and what it touches.
    fn resized(&mut self, id: WindowId) {
        let now = self.now();
        let Some(w) = self.windows.get_mut(&id) else { return };
        let scale = w.scale() as f32;
        let (own, m) = (w.content(), w.margin());
        if let Some((surface, _)) = &mut w.graphics {
            let all = w.window.inner_size();
            surface.resize(all.width, all.height);
            surface.set_margin(m);
        }
        let fullscreen = w.window.fullscreen().is_some();
        #[cfg(not(any(windows, target_os = "macos")))]
        let tiled = self.x11.as_ref().is_some_and(|x| x.is_tiled(&w.window));
        #[cfg(any(windows, target_os = "macos"))]
        let tiled = false;
        w.note_place();
        let core = &mut w.ui.core;
        #[cfg(target_os = "macos")]
        if w.options.title_bar == TitleBar::Integrated && core.fullscreen != fullscreen {
            tall_title_bar(&w.window, !fullscreen);
        }
        let margin = m as f32 / scale;
        if (core.fullscreen, core.tiled, core.margin) != (fullscreen, tiled, margin) {
            (core.fullscreen, core.tiled, core.margin) = (fullscreen, tiled, margin);
            core.rebuild = true;
        }
        w.ui.input(&mut self.state, now, Input::Maximized(w.window.is_maximized()));
        let size = Size::new(own.width as f32 / scale, own.height as f32 / scale);
        w.ui.input(&mut self.state, now, Input::Resized { size, scale });
    }

    /// Adapts all windows to a change in what is around them.
    #[cfg(not(any(windows, target_os = "macos")))]
    fn surroundings_changed(&mut self, el: &ActiveEventLoop) {
        if let Some(x) = &self.x11 {
            x.catch_up();
        }
        self.look_around(el);
        let ids: Vec<_> = self.windows.keys().copied().collect();
        for id in ids {
            if let Some(w) = self.windows.get_mut(&id) {
                let round = self.composited && w.graphics.as_ref().is_some_and(|g| g.0.is_transparent());
                w.ui.core.rebuild |= w.ui.core.round_corners != round;
                w.ui.core.round_corners = round;
                let away = self.x11.as_ref().is_some_and(|x| x.is_away(&w.window));
                w.set_hidden(w.covered, away && w.shown);
            }
            self.resized(id);
            self.fit_margin(id);
            if let Some(w) = self.windows.get(&id).filter(|w| w.ui.needs_frame()) {
                w.window.request_redraw();
            }
        }
    }

    /// Gives a window a margin or takes it away, if that has changed.
    #[cfg(not(any(windows, target_os = "macos")))]
    fn fit_margin(&mut self, id: WindowId) {
        let Some((w, x)) = self.windows.get_mut(&id).zip(self.x11.as_ref()) else { return };
        // Not all window managers count the margin when a window fills the screen.
        let fullscreen = w.ui.core.fullscreen;
        let wanted = self.margins && w.ui.core.framed && w.ui.core.round_corners && !fullscreen;
        if wanted == w.has_margin {
            return;
        }
        let own = w.content();
        let resize = !fullscreen && !std::mem::take(&mut w.was_fullscreen);
        w.was_fullscreen |= fullscreen;
        w.has_margin = wanted;
        let m = w.margin();
        w.set_least_size();
        x.set_margin(&w.window, wanted.then_some(m));
        w.input_area = None;
        if resize {
            let _ = w.window.request_inner_size(PhysicalSize::new(own.width + 2 * m, own.height + 2 * m));
        }
        w.window.request_redraw();
        self.resized(id);
    }

    /// Starts over with a new graphics device after the old one was lost. If there is none
    /// yet, the windows stay as they are and it is tried again.
    fn replace_gpu(&mut self, el: &ActiveEventLoop) {
        log::warn!("replacing the graphics device");
        let now = self.now();
        let since = *self.without_gpu.get_or_insert(now);
        match self.new_graphics(el) {
            Ok(()) => self.without_gpu = None,
            Err(e) if now - since > REPLACE_WITHIN => self.fail(el, e),
            Err(e) => {
                log::warn!("no graphics device yet: {e}");
                self.gpu = None;
                for w in self.windows.values_mut() {
                    (w.asked, w.retry) = (None, Some(now + PATIENCE));
                }
            }
        }
    }

    fn new_graphics(&mut self, el: &ActiveEventLoop) -> Result<(), AppError> {
        // A window can only have one surface at a time.
        for w in self.windows.values_mut() {
            w.graphics = None;
        }
        self.gpu = None;
        let ids: Vec<_> = self.windows.keys().copied().collect();
        for id in ids {
            let w = &self.windows[&id];
            let (window, transparent) = (w.window.clone(), w.options.see_through());
            let g = self.graphics(el, &window, transparent)?;
            if let Some(w) = self.windows.get_mut(&id) {
                (w.graphics, w.retry) = (Some(g), None);
            }
            // The new surface does not know the margin yet.
            self.resized(id);
            window.request_redraw();
        }
        Ok(())
    }

    fn fail(&mut self, el: &ActiveEventLoop, e: AppError) {
        log::error!("{e}");
        self.error = Some(e);
        el.exit();
    }

    fn redraw(&mut self, el: &ActiveEventLoop, id: WindowId) {
        if self.gpu.as_ref().is_none_or(Gpu::is_lost) {
            return self.replace_gpu(el);
        }
        let start = Instant::now();
        let Some(w) = self.windows.get_mut(&id) else { return };
        w.asked = None;
        let mut ready = false;
        let seen = !w.shown || !w.hidden();
        if let Some((surface, renderer)) = w.graphics.as_mut().filter(|_| seen) {
            ready = match renderer.acquire(surface) {
                Ok(r) => r,
                Err(e) => return self.fail(el, AppError::Gpu(e)),
            };
        }
        // This is where the display sets the pace. What the user did in the meantime should
        // be in this frame and not in the next.
        if ready && w.shown && !w.waited && start.elapsed() > Duration::from_millis(1) {
            w.waited = true;
            w.window.request_redraw();
            return;
        }
        w.waited = false;
        let now = self.now();
        self.update(id, now);
        #[cfg(not(any(windows, target_os = "macos")))]
        self.fit_margin(id);
        let Some(w) = self.windows.get_mut(&id) else { return };
        #[cfg(windows)]
        crate::windows::set_maximize_button(&w.window, w.ui.core.maximize_button, w.ui.core.scale);
        #[cfg(not(any(windows, target_os = "macos")))]
        if let Some(x) = self.x11.as_ref().filter(|_| w.has_margin) {
            let (own, m) = (w.content(), w.margin());
            // The rest of the margin belongs to whatever is behind it.
            let grip = (w.ui.core.grip * w.ui.core.scale).round() as u32;
            let area = [m - grip, m - grip, own.width + 2 * grip, own.height + 2 * grip];
            if w.input_area.replace(area) != Some(area) {
                x.set_input_area(&w.window, area);
            }
        }
        let clear = if w.ui.core.framed && w.ui.core.round_corners {
            Color::TRANSPARENT
        } else {
            let k = w.ui.background();
            k.fade(if w.options.backdrop == Backdrop::Transparent { 0.0 } else { w.ui.core.frame_opacity })
        };
        let scale = w.ui.core.scale;
        let window = w.window.clone();
        let (radius, strength) = w.ui.core.shadow;
        #[cfg(not(any(windows, target_os = "macos")))]
        if let (Some(s), Some(wayland), true) = (&mut w.shadow, &mut self.wayland, ready) {
            let size = window.inner_size().to_logical(window.scale_factor());
            s.fit(wayland, (size.width, size.height), radius * w.zoom as f32, strength);
        }
        let Some((surface, renderer)) = &mut w.graphics else { return };
        surface.set_kept(self.composited);
        surface.set_shadow(renderer.gpu(), radius, scale, strength);
        let mut drawn = false;
        if ready {
            drawn = match renderer.render(surface, w.ui.scene(), scale, clear, || window.pre_present_notify()) {
                Ok(d) => d,
                Err(e) => return self.fail(el, AppError::Gpu(e)),
            };
        }
        self.frames += drawn as u64;
        let unfinished = renderer.is_unfinished();
        if !w.shown {
            w.shown = true;
            w.window.set_visible(true);
            // Nothing else is urgent now.
            w.ui.core.text.borrow().look_ahead();
            // Some systems discard what was drawn while hidden.
            surface.forget_frame();
            w.window.request_redraw();
        }
        if w.access_active {
            let (ui, title) = (&w.ui, &w.title);
            w.access.update_if_active(|| ui.access_tree_for_system(title));
        }
        if w.cursor != w.ui.core.cursor {
            w.cursor = w.ui.core.cursor;
            w.window.set_cursor(w.cursor);
        }
        let restart = std::mem::take(&mut w.ui.core.ime_restart);
        if restart {
            w.window.set_ime_allowed(false);
        }
        if restart || w.ime_area != w.ui.core.ime_area {
            w.ime_area = w.ui.core.ime_area;
            w.window.set_ime_allowed(w.ime_area.is_some());
            if let Some(r) = w.ime_area {
                let y = if takes_a_point(el) { r.bottom() } else { r.y };
                let (at, k) = (w.on_system(pt(r.x, y)), w.zoom as f32);
                w.window.set_ime_cursor_area(at, LogicalSize::new(r.w * k, r.h * k));
            }
        }
        // A window that cannot be shown, for example because its display sleeps, only checks
        // back now and then. The system tells when a hidden one can be seen again.
        w.retry = (!drawn && !w.hidden()).then_some(now + PATIENCE);
        if (w.ui.needs_frame() || unfinished) && drawn {
            w.window.request_redraw();
        }
        self.run_commands(el, id);
    }

    /// Brings a window's interface up to date without showing it.
    fn update(&mut self, id: WindowId, now: f64) {
        let Some(w) = self.windows.get_mut(&id) else { return };
        w.ui.frame(&mut self.state, now);
        if std::mem::take(&mut w.ui.core.changed) {
            self.refresh(|w| w != id);
        }
    }

    fn run_commands(&mut self, el: &ActiveEventLoop, id: WindowId) {
        if self.obey(el, id) {
            self.ask_to_close(el, id);
        }
    }
    /// Does what callbacks asked for. Returns whether the window should close, which comes
    /// last, because another window may be opened to take its place.
    fn obey(&mut self, el: &ActiveEventLoop, id: WindowId) -> bool {
        let Some(w) = self.windows.get_mut(&id) else { return false };
        let mut closing = false;
        for c in w.ui.take_commands() {
            let Some(w) = self.windows.get_mut(&id) else { return closing };
            match c {
                Command::CloseWindow => closing = true,
                Command::Minimize => w.window.set_minimized(true),
                Command::ToggleMaximize => w.window.set_maximized(!w.window.is_maximized()),
                // As with the green button. winit would come out of step with the system when it
                // is asked again while the window is still growing.
                #[cfg(target_os = "macos")]
                Command::ToggleFullscreen if w.window.is_resizable() => {
                    if let Some(w) = ns_window(&w.window) {
                        w.toggleFullScreen(None);
                    }
                }
                Command::ToggleFullscreen => {
                    let on = w.window.fullscreen().is_none();
                    w.window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
                }
                Command::DragWindow => log_err(w.window.drag_window()),
                Command::ShowWindowMenu => {
                    #[cfg(not(any(windows, target_os = "macos")))]
                    if let Some(x) = &self.x11 {
                        x.show_window_menu(&w.window);
                    }
                    if let Some(p) = w.ui.pointer() {
                        w.window.show_window_menu(w.on_system(p));
                    }
                }
                Command::ResizeWindow(h, v) => {
                    if let Some(d) = direction(h, v) {
                        log_err(w.window.drag_resize_window(d));
                    }
                }
                Command::SetTitle(t) => {
                    w.window.set_title(&t);
                    w.title = t;
                }
                Command::OpenWindow(n) => {
                    if let Err(e) = self.open(el, Some(n)) {
                        self.fail(el, e);
                    }
                }
                Command::OpenUrl(url) => crate::links::open(&url),
                Command::RevealFile(path) => crate::links::reveal(&path),
                Command::Settings(s) => {
                    self.settings = s.clone();
                    for w in self.windows.values_mut() {
                        w.ui.apply_settings(s.clone());
                        w.window.request_redraw();
                    }
                    self.fit_zoom(el);
                }
                Command::Quit => el.exit(),
            }
        }
        if !closing
            && let Some(w) = self.windows.get_mut(&id)
            && let Some((dialog, chosen)) = w.ui.core.asking.next.take()
        {
            crate::files::ask(&w.window, dialog, chosen);
        }
        closing
    }

    /// Tells the interface where the pointer is, unless it only follows a finger.
    fn pointer_is_at(&mut self, el: &ActiveEventLoop, id: WindowId, p: PhysicalPosition<f64>) {
        let Some(w) = self.windows.get(&id).filter(|w| w.touches == 0) else { return };
        let (scale, m) = (w.scale(), w.margin() as f64);
        let p = PhysicalPosition::new(p.x - m, p.y - m).to_logical::<f32>(scale);
        self.input(el, id, Input::PointerMoved(pt(p.x, p.y)));
    }

    /// Closes a window if the app agrees.
    fn ask_to_close(&mut self, el: &ActiveEventLoop, id: WindowId) {
        if self.may_go(el, id) {
            self.close(el, id);
        }
    }
    /// Ends the app if it agrees, which it is asked if its main window is open.
    #[cfg(target_os = "macos")]
    fn ask_to_quit(&mut self, el: &ActiveEventLoop) {
        if self.main_window().is_none_or(|id| self.may_go(el, id)) {
            el.exit();
        }
    }
    #[cfg(target_os = "macos")]
    fn main_window(&self) -> Option<WindowId> {
        self.windows.iter().find(|(_, w)| w.name.is_none()).map(|(id, _)| *id)
    }
    /// Whether the app agrees that a window closes.
    fn may_go(&mut self, el: &ActiveEventLoop, id: WindowId) -> bool {
        let now = self.now();
        let main = self.windows.get_mut(&id).filter(|w| w.name.is_none());
        if let (Some(w), Some(may_close)) = (main, self.may_close.clone()) {
            let state = &mut self.state;
            let active = w.ui.core.window_active;
            // What it says may depend on what is just being typed.
            let focus = w.ui.leave(state, now);
            let may = w.ui.with_cx(now, |cx| may_close(state, cx));
            if !may {
                w.ui.stay(state, now, focus, active);
            }
            self.obey(el, id);
            self.refresh(|_| true);
            if !may {
                // It asks in the window, which therefore should be seen.
                if let Some(w) = self.windows.get(&id) {
                    w.window.set_minimized(false);
                }
            }
            return may;
        }
        true
    }

    /// Shows what every app has in the bar at the top of the screen. This comes before the first
    /// window, because the system adds windows to the menus when they open.
    #[cfg(target_os = "macos")]
    fn open_menus(&mut self) {
        use crate::menus::{Has, bar};
        let wake = self.wake.clone();
        let new = crate::macos::MenuBar::new(move |tag| drop(wake.send_event(UserEvent::Menu(tag))));
        let Some(mut system) = new else { return };
        system.show(bar::<S>(&[], &system.name, Has { open: true, edits: Default::default() }));
        self.menus = Some(SystemMenus { bar: system, front: None, active: false, owner: None });
    }
    /// Lets the bar at the top of the screen show the menus of the window that is in use.
    #[cfg(target_os = "macos")]
    fn show_menus(&mut self) {
        let main = self.main_window();
        let Some(m) = &mut self.menus else { return };
        let active = self.windows.iter().find(|(_, w)| w.ui.core.window_active).map(|(id, _)| *id);
        let front = active.or(m.front).filter(|id| self.windows.contains_key(id)).or(main);
        let turned = (m.front, m.active) != (front, active.is_some());
        (m.front, m.active) = (front, active.is_some());
        // Not `any`, because all of them have to be reset.
        let changed = self.windows.values_mut().fold(turned, |c, w| c | std::mem::take(&mut w.ui.core.menus_changed));
        let Some(w) = front.filter(|_| changed).and_then(|id| self.windows.get(&id)) else { return };
        let main_ui = main.and_then(|id| self.windows.get(&id)).map(|w| &w.ui);
        m.owner = if w.ui.has_menus() { front } else { main };
        m.bar.show(w.ui.system_menus(main_ui, &m.bar.name));
        m.bar.leave_keys(m.active, m.owner != front);
    }
    #[cfg(target_os = "macos")]
    fn choose(&mut self, el: &ActiveEventLoop, tag: isize) {
        use crate::menus::Act;
        let now = self.now();
        let Some(m) = &self.menus else { return };
        let act = m.bar.act(tag).cloned();
        log::debug!("menus: {act:?} was chosen");
        match act {
            Some(Act::Own(path)) => {
                let Some(id) = m.owner else { return };
                let Some(w) = self.windows.get_mut(&id) else { return };
                w.ui.choose(&mut self.state, now, &path);
                self.settle(el, id);
            }
            Some(Act::Edit(c)) => {
                let active = self.windows.iter_mut().find(|(_, w)| w.ui.core.window_active);
                let Some((&id, w)) = active else { return crate::macos::edit_in_panel(c) };
                w.ui.edit(&mut self.state, now, c);
                self.settle(el, id);
            }
            Some(Act::Quit) => self.ask_to_quit(el),
            Some(Act::Nothing | Act::Native(_)) | None => {}
        }
    }

    /// Notes where a window is, for the next time.
    fn remember(&mut self, id: WindowId) {
        let (Some(places), Some(w)) = (&mut self.places, self.windows.get_mut(&id)) else { return };
        // Window managers add a frame without telling, which changes the position.
        w.note_place();
        if let Some(p) = w.place {
            places.set(w.name.as_deref().unwrap_or_default(), Place { maximized: w.window.is_maximized(), ..p });
        }
    }

    fn close(&mut self, el: &ActiveEventLoop, id: WindowId) {
        self.remember(id);
        let now = self.now();
        if let Some(w) = self.windows.get_mut(&id) {
            w.ui.leave(&mut self.state, now);
            self.obey(el, id);
            self.refresh(|other| other != id);
        }
        let Some(old) = self.windows.remove(&id) else { return };
        match self.windows.values_mut().next() {
            // Timers belong to the app, whichever window they were started from.
            Some(w) => w.ui.core.timers.extend(old.ui.core.timers),
            None => el.exit(),
        }
    }

    /// Passes changed system settings on to all windows.
    fn set_system(&mut self, el: &ActiveEventLoop, s: SystemSettings) {
        if self.system == s {
            return;
        }
        self.system = s.clone();
        let now = self.now();
        for w in self.windows.values_mut() {
            w.ui.input(&mut self.state, now, Input::System(s.clone()));
            w.window.request_redraw();
        }
        self.fit_zoom(el);
    }
    fn zoom(&self, el: &ActiveEventLoop) -> f64 {
        // On X11, desktops raise the resolution of the screen for larger text.
        #[cfg(not(any(windows, target_os = "macos")))]
        if winit::platform::x11::ActiveEventLoopExtX11::is_x11(el) {
            return self.settings.zoom(1.0);
        }
        let _ = el;
        self.settings.zoom(self.system.text_scale)
    }
    /// Draws everything larger or smaller if the user has changed that.
    fn fit_zoom(&mut self, el: &ActiveEventLoop) {
        let zoom = self.zoom(el);
        let changed: Vec<_> = self.windows.iter().filter(|(_, w)| w.zoom != zoom).map(|(id, _)| *id).collect();
        for id in changed {
            let Some(w) = self.windows.get_mut(&id) else { continue };
            #[cfg(not(any(windows, target_os = "macos")))]
            let (own, before) = (w.content(), w.margin() as i32);
            w.zoom = zoom;
            w.set_least_size();
            #[cfg(not(any(windows, target_os = "macos")))]
            if let Some(x) = self.x11.as_ref().filter(|_| w.has_margin) {
                // The shadow takes more room, which should not come from what is inside.
                let m = w.margin();
                x.set_margin(&w.window, Some(m));
                let _ = w.window.request_inner_size(PhysicalSize::new(own.width + 2 * m, own.height + 2 * m));
                if let Ok(at) = w.window.outer_position() {
                    let by = before - m as i32;
                    w.window.set_outer_position(PhysicalPosition::new(at.x + by, at.y + by));
                }
            }
            if !w.options.resizable {
                let around = if w.has_margin { MARGIN * zoom } else { 0.0 };
                let _ = w.window.request_inner_size(with_margin(zoomed(w.options.size, zoom, None), around as f32));
            }
            self.resized(id);
        }
    }
    /// Runs updates sent from other threads.
    fn run_jobs(&mut self, el: &ActiveEventLoop) {
        // The main window if it is open, so that its title and the like can be changed.
        let id = self.windows.iter().min_by_key(|(_, w)| w.name.is_some()).map(|(id, _)| *id);
        let now = self.now();
        // They only wake the app once, so without a window they have to be remembered.
        self.more_jobs = id.is_none();
        let Some(id) = id else { return };
        let mut any = false;
        while let Some(w) = self.windows.get_mut(&id)
            && let Some(j) = self.jobs.next()
        {
            let state = &mut self.state;
            w.ui.with_cx(now, |cx| j(state, cx));
            any = true;
            // A busy thread can send them faster than they are done.
            if self.now() > now + JOB_TIME {
                self.more_jobs = true;
                break;
            }
        }
        if any {
            self.refresh(|_| true);
            self.run_commands(el, id);
        }
    }
    /// All windows show the same state, so a change may concern any of them.
    fn refresh(&mut self, which: impl Fn(WindowId) -> bool) {
        for (_, w) in self.windows.iter_mut().filter(|(id, _)| which(**id)) {
            w.ui.invalidate();
            w.window.request_redraw();
        }
    }

    /// What it means that something scrolled by some lines, as `winit` calls what is a notch of
    /// a wheel, and on some systems also a small movement on a trackpad.
    #[cfg(target_os = "macos")]
    fn lines(&mut self, _: WindowId, x: f32, y: f32) -> Vec<Input> {
        vec![wheel::turned(x, y)]
    }
    #[cfg(windows)]
    fn lines(&mut self, id: WindowId, x: f32, y: f32) -> Vec<Input> {
        let now = self.now();
        let Some(w) = self.windows.get_mut(&id) else { return Vec::new() };
        if crate::windows::pinches() {
            return vec![Input::Pinch(wheel::zoom(y))];
        }
        let (across, down) = crate::windows::notch(w.ui.core.window);
        let (x, y) = (x * across, y * down);
        if crate::windows::is_trackpad(x) {
            return w.strokes.moved(pt(x, y) * wheel::NOTCH, wheel::End::Coasting, now);
        }
        vec![wheel::turned(x, y)]
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    fn lines(&mut self, id: WindowId, x: f32, y: f32) -> Vec<Input> {
        use crate::x11::Scroller;
        if let Some((x, y)) = self.wayland.as_mut().and_then(|w| w.turned()) {
            return vec![wheel::turned(x, y)];
        }
        let now = self.now();
        let Some(w) = self.windows.get_mut(&id) else { return Vec::new() };
        match self.x11.as_mut().map_or(Scroller::Wheel, |d| d.scroller(now)) {
            Scroller::Trackpad(_) if x == 0.0 && y == 0.0 => w.strokes.end().into_iter().collect(),
            Scroller::Trackpad(end) => w.strokes.moved(pt(x, y) * wheel::NOTCH, end, now),
            Scroller::Buttons if !self.buttons.counts(x, y, now) => Vec::new(),
            Scroller::Buttons | Scroller::Wheel => vec![wheel::turned(x, y)],
        }
    }
    /// What it means that something scrolled by some pixels.
    #[cfg(any(windows, target_os = "macos"))]
    fn pixels(&mut self, _: WindowId, delta: Point, phase: WheelPhase) -> Vec<Input> {
        vec![Input::Wheel { delta, precise: true, phase }]
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    fn pixels(&mut self, id: WindowId, delta: Point, phase: WheelPhase) -> Vec<Input> {
        // Also what `winit` makes of a wheel that moves by less than a notch.
        if let Some((x, y)) = self.wayland.as_mut().and_then(|w| w.turned()) {
            return if (x, y) == (0.0, 0.0) { Vec::new() } else { vec![wheel::turned(x, y)] };
        }
        let now = self.now();
        let Some(w) = self.windows.get_mut(&id) else { return Vec::new() };
        // Desktops do not say that a gesture has ended when its window loses the pointer.
        let mut all = Vec::new();
        if delta != Point::ZERO {
            all = w.strokes.moved(delta, wheel::End::Told, now);
        }
        if phase == WheelPhase::Ended {
            all.extend(w.strokes.end());
        }
        all
    }
    /// Ends gestures of which nothing has been heard for a while.
    fn end_strokes(&mut self, el: &ActiveEventLoop) {
        let now = self.now();
        let over = |w: &Win<S>| w.strokes.ends_at().is_some_and(|t| t <= now + 0.001);
        let ids: Vec<_> = self.windows.iter().filter(|(_, w)| over(w)).map(|(id, _)| *id).collect();
        for id in ids {
            if let Some(end) = self.windows.get_mut(&id).and_then(|w| w.strokes.end()) {
                self.input(el, id, end);
            }
        }
    }

    fn input(&mut self, el: &ActiveEventLoop, id: WindowId, i: Input) {
        let now = self.now();
        let Some(w) = self.windows.get_mut(&id) else { return };
        w.ui.core.waited = self.turn.waited;
        w.ui.input(&mut self.state, now, i);
        self.settle(el, id);
    }
    /// Lets everybody know after something has happened in a window.
    fn settle(&mut self, el: &ActiveEventLoop, id: WindowId) {
        let Some(w) = self.windows.get_mut(&id) else { return };
        let changed = std::mem::take(&mut w.ui.core.changed);
        if w.ui.needs_frame() {
            w.window.request_redraw();
        }
        if changed {
            self.refresh(|w| w != id);
        }
        // Some requests, such as moving the window, only work right away.
        self.run_commands(el, id);
    }
}

impl<S: 'static> ApplicationHandler<UserEvent> for Shell<S> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        #[cfg(target_os = "macos")]
        self.open_menus();
        if let Err(e) = self.open(el, None) {
            self.fail(el, e);
        }
    }

    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        self.turn.begin(self.now());
        if self.more_jobs {
            self.run_jobs(el);
        }
        if !matches!(cause, StartCause::ResumeTimeReached { .. }) {
            return;
        }
        self.end_strokes(el);
        let now = self.now();
        let due = |w: &Win<S>| w.next_wake().is_some_and(|t| t <= now + 0.001);
        let ids: Vec<_> = self.windows.iter().filter(|(_, w)| due(w)).map(|(id, _)| *id).collect();
        for id in ids {
            let Some(w) = self.windows.get_mut(&id) else { continue };
            w.window.request_redraw();
            if w.asked.replace(now).is_some() {
                // It cannot be seen, but its timers still count.
                self.update(id, now);
                self.run_commands(el, id);
            }
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        let ids: Vec<_> = self.windows.keys().copied().collect();
        let now = self.now();
        for id in ids {
            self.remember(id);
            if let Some(w) = self.windows.get_mut(&id) {
                w.ui.leave(&mut self.state, now);
            }
        }
        if let Some(quit) = self.quit.take() {
            quit(&mut self.state);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        #[cfg(windows)]
        if let Some(t) = crate::windows::take_text()
            && let Some(id) = self.windows.iter().find(|(_, w)| w.ui.core.window_active).map(|(id, _)| *id)
        {
            self.input(el, id, Input::Ime(ImeEvent::Commit(t)));
        }
        let back = self.windows.iter_mut().filter_map(|(id, w)| Some((*id, w.comeback.take()?)));
        for (id, p) in back.collect::<Vec<_>>() {
            self.pointer_is_at(el, id, p);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        if let Some(w) = &mut self.wayland {
            w.listen();
        }
        if self.exit_after.is_some_and(|t| self.now() >= t) {
            if self.frames == 0 {
                self.error = Some(AppError::Window("nothing was shown".into()));
            }
            return el.exit();
        }
        // Nothing is said at the end of the animation with which a window leaves the full screen.
        #[cfg(target_os = "macos")]
        for id in self.windows.keys().copied().collect::<Vec<_>>() {
            if self.windows.get(&id).is_some_and(|w| w.window.fullscreen().is_some() != w.ui.core.fullscreen) {
                self.resized(id);
                self.windows[&id].window.request_redraw();
            }
        }
        let dropped = self.windows.iter_mut().filter(|(_, w)| !w.dropped_files.is_empty());
        let dropped: Vec<_> = dropped.map(|(id, w)| (*id, std::mem::take(&mut w.dropped_files))).collect();
        for (id, files) in dropped {
            if let Some(w) = self.windows.get_mut(&id) {
                w.hovered_files.clear();
            }
            self.input(el, id, Input::FilesDropped(files));
        }
        #[cfg(target_os = "macos")]
        self.show_menus();
        let windows = self.windows.values();
        let next = windows.flat_map(|w| [w.next_wake(), w.strokes.ends_at()]).flatten().chain(self.exit_after);
        let next = next.reduce(f64::min);
        el.set_control_flow(match next {
            _ if self.more_jobs && !self.windows.is_empty() => ControlFlow::Poll,
            Some(t) => wait_until(self.epoch, t),
            None => ControlFlow::Wait,
        });
        self.turn.ended = self.now();
    }

    fn user_event(&mut self, el: &ActiveEventLoop, e: UserEvent) {
        match e {
            #[cfg(not(any(windows, target_os = "macos")))]
            UserEvent::Surroundings => self.surroundings_changed(el),
            #[cfg(target_os = "macos")]
            UserEvent::Menu(tag) => self.choose(el, tag),
            UserEvent::Wake => {
                if let Some(s) = self.system_news.try_iter().last() {
                    self.set_system(el, s);
                }
                self.run_jobs(el);
            }
            UserEvent::Access(e) => {
                use accesskit_winit::WindowEvent as W;
                let Some(w) = self.windows.get_mut(&e.window_id) else { return };
                match e.window_event {
                    W::InitialTreeRequested => {
                        w.access_active = true;
                        let (ui, title) = (&w.ui, &w.title);
                        w.access.update_if_active(|| ui.access_tree_for_system(title));
                    }
                    W::ActionRequested(r) => self.input(el, e.window_id, Input::Access(r)),
                    W::AccessibilityDeactivated => w.access_active = false,
                }
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, e: WindowEvent) {
        if let Some(p) = self.windows.get_mut(&id).and_then(|w| w.comeback.before(&e)) {
            self.pointer_is_at(el, id, p);
        }
        let Some(w) = self.windows.get_mut(&id) else { return };
        w.access.process_event(&w.window, &e);
        let scale = w.scale();
        let logical = |p: PhysicalPosition<f64>| {
            let p = p.to_logical::<f32>(scale);
            pt(p.x, p.y)
        };
        let m = w.margin() as f64;
        let inside = |p: PhysicalPosition<f64>| logical(PhysicalPosition::new(p.x - m, p.y - m));
        let input = match e {
            WindowEvent::RedrawRequested => return self.redraw(el, id),
            WindowEvent::CloseRequested => return self.ask_to_close(el, id),
            WindowEvent::Moved(_) => return w.note_place(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let px = w.window.inner_size();
                // Windows gives minimised windows no size at all, or that of the title bar that they
                // once were on the desktop.
                let none = px.width == 0 || px.height == 0 || cfg!(windows) && w.window.is_minimized() == Some(true);
                if cfg!(windows) {
                    w.set_hidden(w.covered, none);
                }
                if none {
                    return;
                }
                // The new size should show at once, or the edges lag behind the pointer.
                w.waited = true;
                w.window.request_redraw();
                #[cfg(not(any(windows, target_os = "macos")))]
                if let (Some(x), WindowEvent::ScaleFactorChanged { .. }, true) = (&self.x11, &e, w.has_margin) {
                    x.set_margin(&w.window, Some(w.margin()));
                }
                return self.resized(id);
            }
            WindowEvent::Occluded(covered) => return w.set_hidden(covered, w.away),
            WindowEvent::ThemeChanged(t) => {
                return self.set_system(el, SystemSettings { appearance: appearance(Some(t)), ..self.system.clone() });
            }
            WindowEvent::Focused(a) => {
                // The user may just have been to the system's settings.
                #[cfg(any(windows, target_os = "macos"))]
                if a {
                    w.ui.core.double_click = crate::system::double_click_time();
                    self.set_system(el, crate::system::read(self.system.appearance));
                }
                Input::WindowActive(a)
            }
            WindowEvent::CursorMoved { position, .. } => return self.pointer_is_at(el, id, position),
            WindowEvent::CursorLeft { .. } => {
                // The rest of a gesture goes to another window.
                if let Some(end) = w.strokes.end() {
                    self.input(el, id, end);
                }
                Input::PointerLeft
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    MouseButton::Middle => PointerButton::Middle,
                    MouseButton::Back => PointerButton::Back,
                    MouseButton::Forward => PointerButton::Forward,
                    MouseButton::Other(_) => return,
                };
                Input::PointerButton { button, pressed: state == ElementState::Pressed }
            }
            WindowEvent::MouseWheel { delta: MouseScrollDelta::LineDelta(x, y), .. } => {
                for i in self.lines(id, x, y) {
                    self.input(el, id, i);
                }
                return;
            }
            WindowEvent::MouseWheel { delta: MouseScrollDelta::PixelDelta(p), phase, .. } => {
                use winit::event::TouchPhase as T;
                let phase = match phase {
                    T::Started => WheelPhase::Began,
                    T::Moved => WheelPhase::Moved,
                    T::Ended | T::Cancelled => WheelPhase::Ended,
                };
                let delta = logical(p);
                for i in self.pixels(id, delta, phase) {
                    self.input(el, id, i);
                }
                return;
            }
            WindowEvent::PinchGesture { delta, .. } => Input::Pinch(delta as f32),
            WindowEvent::Touch(t) => {
                use winit::event::TouchPhase as T;
                let phase = match t.phase {
                    T::Started => TouchPhase::Down,
                    T::Moved => TouchPhase::Move,
                    T::Ended => TouchPhase::Up,
                    T::Cancelled => TouchPhase::Cancel,
                };
                match t.phase {
                    T::Started => w.touches += 1,
                    T::Ended | T::Cancelled => w.touches = w.touches.saturating_sub(1),
                    T::Moved => {}
                }
                Input::Touch { id: t.id, phase, pos: inside(t.location) }
            }
            WindowEvent::ModifiersChanged(m) => {
                let s = m.state();
                w.mods =
                    Modifiers { shift: s.shift_key(), ctrl: s.control_key(), alt: s.alt_key(), meta: s.super_key() };
                Input::Modifiers(w.mods)
            }
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                if is_synthetic {
                    return;
                }
                let plain = event.key_without_modifiers();
                let (key, mods) =
                    shortcut_key(event.logical_key, plain, event.physical_key, w.mods, cfg!(target_os = "macos"));
                let e = KeyEvent { key, text: event.text.map(|t| t.to_string()), mods, repeat: event.repeat };
                Input::Key { event: e, pressed: event.state == ElementState::Pressed }
            }
            WindowEvent::Ime(Ime::Preedit(t, c)) => Input::Ime(ImeEvent::Preedit(t, c)),
            WindowEvent::Ime(Ime::Commit(t)) => Input::Ime(ImeEvent::Commit(t)),
            // Whatever was being composed is not going to be finished.
            WindowEvent::Ime(Ime::Disabled) => Input::Ime(ImeEvent::Preedit(String::new(), None)),
            WindowEvent::HoveredFile(p) => {
                w.hovered_files.push(p);
                Input::FilesHovered(w.hovered_files.clone())
            }
            WindowEvent::HoveredFileCancelled => {
                w.hovered_files.clear();
                Input::FilesHovered(Vec::new())
            }
            // The app gets them together, in `about_to_wait`.
            WindowEvent::DroppedFile(p) => return w.dropped_files.push(p),
            _ => return,
        };
        self.input(el, id, input);
    }
}

/// Lets shortcuts work with every keyboard layout. `plain` is what the key gives without
/// modifiers.
fn shortcut_key(key: Key, plain: Key, physical: PhysicalKey, mods: Modifiers, mac: bool) -> (Key, Modifiers) {
    if mac && mods.alt && !mods.ctrl && !mods.meta && matches!(key, Key::Character(_)) {
        // Option makes a special character of the key. As text it still counts.
        return (plain, mods);
    }
    if !(mods.meta || mods.ctrl && !mods.alt) {
        return (key, mods);
    }
    // Where there are no Latin letters, the letter in the same place on a US keyboard counts.
    let foreign = matches!(&key, Key::Character(c) if !c.is_ascii());
    if let (true, PhysicalKey::Code(code)) = (foreign, physical)
        && let Some(letter) = format!("{code:?}").strip_prefix("Key")
    {
        return (Key::Character(letter.to_lowercase().into()), mods);
    }
    let digit = |k: &Key| matches!(k, Key::Character(c) if c.len() == 1 && c.as_bytes()[0].is_ascii_digit());
    match (digit(&key), digit(&plain)) {
        // With Shift, most keyboards give a symbol here, and which one differs.
        (false, true) if mods.shift => (plain, mods),
        // French ones need Shift for the digit itself, so it says nothing more.
        (true, false) => (key, Modifiers { shift: false, ..mods }),
        _ => (key, mods),
    }
}

/// `t` is in seconds after `epoch`. Timers may be set to a time that never comes, which
/// here is anything beyond a century. How far clocks reach depends on the system.
fn wait_until(epoch: Instant, t: f64) -> ControlFlow {
    if t.is_nan() || t > 3.2e9 {
        return ControlFlow::Wait;
    }
    let at = epoch.checked_add(Duration::from_secs_f64(t.max(0.0)));
    at.map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
}

fn log_err<E: std::fmt::Display>(r: Result<(), E>) {
    if let Err(e) = r {
        log::warn!("the window system refused a request: {e}");
    }
}
fn appearance(t: Option<winit::window::Theme>) -> Appearance {
    match t {
        Some(winit::window::Theme::Dark) => Appearance::Dark,
        _ => Appearance::Light,
    }
}
fn direction(h: Option<Edge>, v: Option<Edge>) -> Option<ResizeDirection> {
    use Edge::*;
    Some(match (h, v) {
        (Some(Left), Some(Top)) => ResizeDirection::NorthWest,
        (Some(Right), Some(Top)) => ResizeDirection::NorthEast,
        (Some(Left), Some(Bottom)) => ResizeDirection::SouthWest,
        (Some(Right), Some(Bottom)) => ResizeDirection::SouthEast,
        (Some(Left), _) => ResizeDirection::West,
        (Some(Right), _) => ResizeDirection::East,
        (_, Some(Top)) => ResizeDirection::North,
        (_, Some(Bottom)) => ResizeDirection::South,
        _ => return None,
    })
}
fn with_margin(s: Size, margin: f32) -> LogicalSize<f32> {
    LogicalSize::new(s.w + 2.0 * margin, s.h + 2.0 * margin)
}
/// The size that something needs when all of it is larger, but no more than fits on a screen.
fn zoomed(s: Size, zoom: f64, screen: Option<LogicalSize<f32>>) -> Size {
    let want = Size::new(s.w * zoom as f32, s.h * zoom as f32);
    screen.map_or(want, |screen| fitting(want, s, Size::new(screen.width, screen.height)))
}
/// The size of a new window, which is no larger than fits on a screen, and where it is in the
/// middle of that.
fn in_the_middle(
    screen: Option<&MonitorHandle>,
    size: Size,
    least: Size,
    margin: f32,
) -> (LogicalSize<f32>, Option<PhysicalPosition<i32>>) {
    let Some(m) = screen else {
        return (with_margin(size, margin), None);
    };
    let (scale, at) = (m.scale_factor(), m.position());
    let screen = m.size().to_logical::<f32>(scale);
    let size = fitting(size, least, Size::new(screen.width, screen.height));
    let middle =
        |start: i32, all: f32, own: f32| start + (((all - own).max(0.0) / 2.0 - margin) as f64 * scale).round() as i32;
    let at = PhysicalPosition::new(middle(at.x, screen.width, size.w), middle(at.y, screen.height, size.h));
    // macOS does this by itself, and Wayland does not let apps choose.
    (with_margin(size, margin), (!cfg!(target_os = "macos")).then_some(at))
}
/// The screen that a window was on, unless it is gone or the window could not be moved there.
fn home(el: &ActiveEventLoop, p: &Place) -> Option<MonitorHandle> {
    let area = |m: &MonitorHandle| {
        let (at, s) = (m.position(), m.size());
        Rect::new(at.x as f32, at.y as f32, s.width as f32, s.height as f32)
    };
    let (x, y) = p.at?;
    let on = el.available_monitors().find(|m| area(m).contains(pt(x as f32, y as f32)));
    let screen = on.or_else(|| el.available_monitors().next())?;
    let reach = p.is_in_reach(screen.scale_factor() as f32, el.available_monitors().map(|m| area(&m)));
    reach.then_some(screen)
}
/// Puts a window where it was, if its screen is still there.
fn back_in(
    a: winit::window::WindowAttributes,
    home: Option<&MonitorHandle>,
    p: &Place,
    margin: f32,
) -> winit::window::WindowAttributes {
    let a = a.with_maximized(p.maximized);
    let Some((screen, at)) = home.zip(p.at) else { return a };
    a.with_position(without_margin(at, margin as f64, screen))
}
/// Where a window with a margin is, if what is inside is to be at `at`.
fn without_margin((x, y): (i32, i32), margin: f64, screen: &MonitorHandle) -> PhysicalPosition<i32> {
    let m = (margin * screen.scale_factor()).round() as i32;
    PhysicalPosition::new(x - m, y - m)
}
/// Whether the window system only takes the corner of the area where text is edited. The
/// candidates of an input method then appear right below that point and not below the area.
fn takes_a_point(el: &ActiveEventLoop) -> bool {
    #[cfg(not(any(windows, target_os = "macos")))]
    return winit::platform::x11::ActiveEventLoopExtX11::is_x11(el);
    #[cfg(any(windows, target_os = "macos"))]
    {
        let _ = el;
        false
    }
}
/// Leaves room for a title bar and a taskbar.
fn fitting(want: Size, min: Size, screen: Size) -> Size {
    if screen.w < 200.0 || screen.h < 200.0 {
        return want;
    }
    Size::new(want.w.min(screen.w - 32.0).max(min.w), want.h.min(screen.h - 112.0).max(min.h))
}
#[cfg(target_os = "macos")]
fn integrated(a: winit::window::WindowAttributes, _: Backdrop) -> winit::window::WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    a.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true)
}
/// Makes the title bar as tall as a toolbar, which moves the window buttons to where they
/// belong in a window with a sidebar. When the window fills the screen, the toolbar would lie
/// on top of what the app draws.
#[cfg(target_os = "macos")]
fn tall_title_bar(window: &Window, on: bool) {
    use objc2_app_kit::{NSTitlebarSeparatorStyle, NSToolbar, NSWindowToolbarStyle};
    let (Some(w), Some(main)) = (ns_window(window), objc2::MainThreadMarker::new()) else { return };
    w.setToolbar(on.then(|| NSToolbar::new(main)).as_deref());
    w.setToolbarStyle(NSWindowToolbarStyle::Unified);
    w.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
}
#[cfg(target_os = "macos")]
fn ns_window(window: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(h) = handle.as_raw() else { return None };
    // SAFETY: winit promises a valid `NSView`, which lives as long as `handle`, and this is
    // the main thread.
    unsafe { h.ns_view.cast::<objc2_app_kit::NSView>().as_ref() }.window()
}
#[cfg(windows)]
fn integrated(a: winit::window::WindowAttributes, b: Backdrop) -> winit::window::WindowAttributes {
    use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
    let corners = if b == Backdrop::Transparent { CornerPreference::DoNotRound } else { CornerPreference::Round };
    a.with_decorations(false).with_undecorated_shadow(true).with_corner_preference(corners)
}
#[cfg(not(any(target_os = "macos", windows)))]
fn integrated(a: winit::window::WindowAttributes, _: Backdrop) -> winit::window::WindowAttributes {
    a.with_decorations(false)
}

/// Reports what the user has set for all apps, now and whenever it changes. Returns what is
/// known at once.
#[cfg(not(any(windows, target_os = "macos")))]
fn watch_system(news: Sender<SystemSettings>, wake: EventLoopProxy<UserEvent>) -> SystemSettings {
    let base = crate::system::spoken(|name| std::env::var(name).ok());
    let tell = move |s| news.send(s).is_ok() && wake.send_event(UserEvent::Wake).is_ok();
    crate::system::portal::watch(base.clone(), tell);
    base
}
#[cfg(any(windows, target_os = "macos"))]
fn watch_system(_: Sender<SystemSettings>, _: EventLoopProxy<UserEvent>) -> SystemSettings {
    SystemSettings::default()
}

/// Opens a graphics card before there is a window. Loading OpenGL takes time and memory, which
/// is wasted next to a Vulkan driver, so only that is tried.
fn open_card(display: OwnedDisplayHandle) -> Option<Gpu> {
    let instance = instance(display, false, wgpu::Backends::VULKAN);
    let gpu = Gpu::has_card(&instance).then(|| Gpu::new(instance, None))?.ok()?;
    gpu.compile();
    Some(gpu)
}
fn instance(display: OwnedDisplayHandle, see_through: bool, backends: wgpu::Backends) -> wgpu::Instance {
    let mut d = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display));
    d.backends = backends;
    if cfg!(windows) && see_through {
        // The only combination that reliably shows what is behind a window.
        d.backends = wgpu::Backends::DX12;
        d.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    }
    wgpu::Instance::new(d.with_env())
}
#[cfg(windows)]
fn material(a: winit::window::WindowAttributes, b: Backdrop) -> winit::window::WindowAttributes {
    use winit::platform::windows::{BackdropType, WindowAttributesExtWindows};
    match b {
        Backdrop::Solid => a,
        Backdrop::Blurred => a.with_no_redirection_bitmap(true).with_system_backdrop(BackdropType::TransientWindow),
        Backdrop::Transparent => a.with_no_redirection_bitmap(true),
    }
}
/// Elsewhere the options that winit has for all platforms are enough.
#[cfg(not(windows))]
fn material(a: winit::window::WindowAttributes, _: Backdrop) -> winit::window::WindowAttributes {
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::KeyCode;

    #[test]
    fn events_wait_as_long_as_a_frame_takes() {
        let mut t = Turn::default();
        t.begin(1.0);
        // Nothing to do for a while, so the next event was handled at once.
        t.ended = 1.01;
        t.begin(2.0);
        assert_eq!(t.waited, 0.0);
        // Drawing took long, and there was something new right after it.
        t.ended = 2.3;
        t.begin(2.3);
        assert!((t.waited - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_pointer_that_comes_back_where_it_was_is_there_again() {
        let device_id = winit::event::DeviceId::dummy();
        let at = PhysicalPosition::new(3.0, 4.0);
        let moved = WindowEvent::CursorMoved { device_id, position: at };
        let (entered, left) = (WindowEvent::CursorEntered { device_id }, WindowEvent::CursorLeft { device_id });
        let click = WindowEvent::MouseInput { device_id, state: ElementState::Pressed, button: MouseButton::Left };
        let mut c = Comeback::default();
        let mut hear = |all: &[&WindowEvent]| all.iter().map(|e| c.before(e)).collect::<Vec<_>>();
        // Nobody knows where it is yet.
        assert_eq!(hear(&[&entered, &click]), [None, None]);
        assert_eq!(hear(&[&entered, &moved, &click]), [None, None, None]);
        assert_eq!(hear(&[&left, &entered, &click, &click]), [None, None, Some(at), None]);
        assert_eq!(hear(&[&left, &click, &click]), [None, Some(at), None]);
        assert_eq!(hear(&[&left, &entered, &left, &WindowEvent::Focused(true)]), [None; 4]);
    }

    #[test]
    fn slow_frames_and_slow_hands_can_double_click() {
        use crate::{Harness, View, button, pt};
        let second_after = |pause: f64, waited: f64, allowed: f64| {
            let mut h = Harness::with_size((), 200.0, 100.0, |_: &(), _| button("Press").el());
            h.move_to(pt(100.0, 50.0));
            h.press();
            h.release();
            h.run(pause);
            (h.ui.core.waited, h.ui.core.double_click) = (waited, allowed);
            h.press();
            h.ui.clicks()
        };
        assert_eq!(second_after(0.1, 0.0, 0.4), 2);
        assert_eq!(second_after(0.6, 0.0, 0.4), 1);
        assert_eq!(second_after(0.6, 0.5, 0.4), 2);
        assert_eq!(second_after(0.6, 0.0, 0.9), 2, "the user may want more time");
    }

    #[test]
    fn closing_a_window_ends_what_is_being_typed() {
        use crate::{Color, Date, Harness, NamedKey, View, bind, color_panel, column, date_picker};
        type Edited = (Date, Color);
        let start = (Date::new(2026, 3, 4).unwrap(), Color::hex(0x336699));
        let view =
            |app: &Edited, _: &ViewCx| column((date_picker(bind!(app.0)).label("Day"), color_panel(bind!(app.1)))).el();
        let close = |h: &mut Harness<Edited>| {
            let now = h.now();
            h.ui.leave(&mut h.state, now);
        };
        let mut h = Harness::with_size(start, 400.0, 700.0, view);
        h.click_label("Day");
        h.key(NamedKey::End);
        h.type_text("31");
        close(&mut h);
        assert_eq!(h.state.0, Date::new(2031, 3, 4).unwrap());
        h.click_label("Hex code");
        h.type_text("f00");
        close(&mut h);
        assert_eq!(h.state.1, Color::hex(0xff0000));
    }

    #[test]
    fn a_window_that_stays_is_as_before() {
        use crate::{Harness, NamedKey, View, bind, button, column, text_field};
        let view = |app: &(String,), _: &ViewCx| {
            column((text_field(bind!(app.0)).label("Name"), button("Save").on_press(|_: &mut (String,), _| {}))).el()
        };
        for tabs in 1..=2 {
            let mut h = Harness::with_size((String::from("Tea and milk"),), 300.0, 200.0, view);
            (0..tabs).for_each(|_| h.key(NamedKey::Tab));
            if tabs == 1 {
                h.key(NamedKey::Home);
                h.key(NamedKey::ArrowRight);
            }
            h.settle();
            let before = h.render().data;
            let now = h.now();
            let focus = h.ui.leave(&mut h.state, now);
            h.ui.stay(&mut h.state, now, focus, true);
            h.settle();
            assert!(h.focused().is_some());
            if tabs == 1 {
                h.type_text("x");
                assert_eq!(h.state.0, "Txea and milk");
            } else {
                assert!(before == h.render().data, "the ring around the button");
            }
        }
    }

    #[test]
    fn a_window_may_close_after_the_app_has_removed_what_has_the_focus() {
        use crate::{Harness, View, column, text_field};
        let view = |rows: &Vec<String>, _: &ViewCx| {
            let field = |i: usize| {
                let b = crate::Binding::new(rows[i].clone(), move |r: &mut Vec<String>, t, _| r[i] = t);
                text_field(b).label(format!("Row {i}")).on_focus_change(move |r: &mut Vec<String>, _, _| r[i].push('.'))
            };
            column((0..rows.len()).map(field).collect::<Vec<_>>()).el()
        };
        let mut h = Harness::with_size(vec![String::new(); 2], 400.0, 300.0, view);
        h.click_label("Row 1");
        assert_eq!(h.state[1], ".");
        // As a callback does right before it closes the window.
        h.state.pop();
        h.ui.invalidate();
        h.ui.leave(&mut h.state, 0.1);
        assert_eq!(h.state, [""]);
    }

    #[test]
    fn updates_wake_the_interface_once_until_it_has_looked() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let woken = Arc::new(AtomicU32::new(0));
        let count = woken.clone();
        let wake = move || {
            count.fetch_add(1, Ordering::SeqCst);
        };
        let (proxy, jobs) = Proxy::<u32>::new(Arc::new(wake));
        for _ in 0..1000 {
            proxy.update(|n, _| *n += 1);
        }
        assert_eq!(woken.load(Ordering::SeqCst), 1);
        assert_eq!(std::iter::from_fn(|| jobs.next()).count(), 1000);
        proxy.update(|n, _| *n += 1);
        assert_eq!(woken.load(Ordering::SeqCst), 2);
        assert!(jobs.next().is_some() && jobs.next().is_none());
    }

    #[test]
    fn an_error_from_main_can_be_read() {
        let e = AppError::Window("the screen is full".into());
        assert_eq!(format!("{e:?}"), "could not open a window: the screen is full");
        let e = AppError::EventLoop(winit::error::EventLoopError::ExitFailure(3));
        assert!(format!("{e:?}").starts_with("could not connect to the window system: "));
    }

    #[test]
    fn distant_timers_do_not_crash() {
        let now = Instant::now();
        assert_eq!(wait_until(now, 2.0), ControlFlow::WaitUntil(now + Duration::from_secs(2)));
        for t in [1.0e10, 1.0e19, f64::MAX, f64::INFINITY, f64::NAN] {
            assert_eq!(wait_until(now, t), ControlFlow::Wait);
        }
    }

    #[test]
    fn windows_open_no_larger_than_the_screen() {
        let (want, min) = (Size::new(1120.0, 760.0), Size::new(360.0, 700.0));
        assert_eq!(fitting(want, min, Size::new(1920.0, 1080.0)), want);
        assert_eq!(fitting(want, min, Size::new(1024.0, 768.0)), Size::new(992.0, 700.0));
        assert_eq!(fitting(want, min, Size::ZERO), want, "some systems do not say");
        // With larger text the least size grows too, but never beyond the screen.
        let screen = Some(LogicalSize::new(1024.0, 768.0));
        assert_eq!(zoomed(Size::new(360.0, 480.0), 1.25, screen), Size::new(450.0, 600.0));
        assert_eq!(zoomed(Size::new(360.0, 480.0), 2.0, screen), Size::new(720.0, 656.0));
    }

    #[test]
    fn shortcuts_work_on_every_keyboard_layout() {
        let press = |c: &str, code, mods| {
            let key = Key::Character(c.into());
            shortcut_key(key.clone(), key, PhysicalKey::Code(code), mods, false).0
        };
        let ctrl = Modifiers { ctrl: true, ..Modifiers::NONE };
        let latin = |c: &str| Key::Character(c.into());
        assert_eq!(press("с", KeyCode::KeyC, ctrl), latin("c"), "Russian");
        assert_eq!(press("ز", KeyCode::KeyC, ctrl), latin("c"), "Persian");
        // Latin layouts go by what is printed on the key, wherever it is.
        assert_eq!(press("a", KeyCode::KeyQ, ctrl), latin("a"), "French");
        assert_eq!(press("с", KeyCode::KeyC, Modifiers::NONE), latin("с"), "typing");

        let both = Modifiers { shift: true, ..ctrl };
        let digit = |c: &str, plain: &str, mods| {
            shortcut_key(latin(c), latin(plain), PhysicalKey::Code(KeyCode::Digit1), mods, false)
        };
        assert_eq!(digit("!", "1", both), (latin("1"), both), "American");
        assert_eq!(digit("1", "&", both), (latin("1"), ctrl), "French");
        assert_eq!(digit("+", "=", both), (latin("+"), both));

        let alt = Modifiers { alt: true, ..Modifiers::NONE };
        let option = |mac| shortcut_key(latin("å"), latin("a"), PhysicalKey::Code(KeyCode::KeyA), alt, mac).0;
        assert_eq!((option(true), option(false)), (latin("a"), latin("å")));
    }
}
