//! Drives an interface without a window, for tests and screenshots.
//!
//! ```no_run
//! # use liquid_rust::*;
//! let mut h = Harness::new(0, |n: &i32, _| button(format!("{n}")).on_press(|n, _| *n += 1));
//! h.click_label("0");
//! assert_eq!(h.state, 1);
//! h.screenshot("counter");
//! ```

use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use crate::core::{Clipboard, Command, Cx, Input, Jobs, Proxy, TouchPhase, Work};
use crate::event::{ImeEvent, Key, KeyEvent, Modifiers, NamedKey, PointerButton, Shortcut, WheelPhase};
use crate::ui::{self, Ui, ViewCx};
use crate::{
    Appearance, Color, FileDialog, FrameStats, Gpu, GpuError, Pixels, Point, Rect, Renderer, Scene, Settings, Size,
    TextSystem, View, pt, rect,
};

/// How long tests wait for work on other threads.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

/// A window that only exists in tests. It finds things by the names that screen readers use,
/// and does what a user would do. Time only advances when told to, so tests are repeatable.
///
/// ```
/// use liquid_rust::*;
///
/// #[derive(Default)]
/// struct Guests { draft: String, names: Vec<String> }
///
/// fn add(app: &mut Guests, _: &mut Cx) {
///     app.names.push(std::mem::take(&mut app.draft));
/// }
/// fn view(app: &Guests, _: &ViewCx) -> El<Guests> {
///     let field = text_field(bind!(app.draft)).label("Name").on_submit(add);
///     column((field, text(format!("Guests: {}", app.names.len())))).el()
/// }
///
/// let mut h = Harness::new(Guests::default(), view);
/// h.click_label("Name");
/// h.type_text("Ada");
/// h.key(NamedKey::Enter);
/// assert_eq!(h.state.names, ["Ada"]);
/// assert!(h.exists("Guests: 1"));
/// ```
pub struct Harness<S: 'static> {
    /// The state of the app. Change it with [`update`](Harness::update), so that the change
    /// shows.
    pub state: S,
    pub(crate) ui: Ui<S>,
    jobs: Jobs<S>,
    now: f64,
    size: Size,
    scale: f32,
    /// Everything the app asked its host to do.
    pub commands: Vec<Command>,
}

thread_local! {
    static TEXT: Rc<RefCell<TextSystem>> = Rc::new(RefCell::new(TextSystem::new()));
    // Never dropped: on macOS, graphics objects cannot be released while a thread ends.
    static RENDERER: RefCell<Option<ManuallyDrop<Renderer>>> = const { RefCell::new(None) };
}

/// An element as assistive technology sees it.
#[derive(Clone, Debug)]
pub struct Found {
    /// Identifies the element for [`accesskit`].
    pub id: accesskit::NodeId,
    /// What it is called.
    pub label: String,
    /// What it shows, such as the text in a field.
    pub value: Option<String>,
    /// What kind of control it is.
    pub role: accesskit::Role,
    /// In logical window coordinates.
    pub rect: Rect,
    /// Everything else that screen readers are told.
    pub node: accesskit::Node,
    /// Whether it has keyboard focus.
    pub focused: bool,
}

impl<S: 'static> Harness<S> {
    /// Creates an 800 by 600 window.
    pub fn new<V: View<S>>(state: S, view: impl Fn(&S, &ViewCx) -> V + 'static) -> Self {
        Self::with_size(state, 800.0, 600.0, view)
    }
    /// Creates a window of this size, for example a narrow one.
    pub fn with_size<V: View<S>>(state: S, w: f32, h: f32, view: impl Fn(&S, &ViewCx) -> V + 'static) -> Self {
        let (proxy, jobs) = Proxy::new(Arc::new(|| {}));
        TEXT.with(|t| t.borrow_mut().shaped = 0);
        let ui = Ui::new(ui::erase(view), TEXT.with(Rc::clone), proxy, Clipboard::local());
        let mut h = Harness { state, ui, jobs, now: 0.0, size: Size::new(w, h), scale: 1.0, commands: Vec::new() };
        h.resize(w, h.size.h);
        h
    }
    /// Uses a high-density display.
    pub fn scale(mut self, k: f32) -> Self {
        self.scale = k;
        self.resize(self.size.w, self.size.h);
        self
    }
    /// Starts in dark mode.
    pub fn dark(mut self) -> Self {
        self.set_appearance(Appearance::Dark);
        self
    }
    /// Changes to light or dark at once, without the transition users see.
    pub fn set_appearance(&mut self, a: Appearance) {
        self.input(Input::System(crate::SystemSettings { appearance: a, ..self.ui.core.system.clone() }));
        self.finish_look();
    }
    /// Replaces all settings.
    pub fn settings(&mut self, s: Settings) {
        self.ui.apply_settings(s);
        self.frame();
        self.finish_look();
    }
    fn finish_look(&mut self) {
        self.ui.finish_look();
        self.frame();
    }
    /// The size of the window.
    pub fn size(&self) -> Size {
        self.size
    }
    /// Changes the size of the window.
    pub fn resize(&mut self, w: f32, h: f32) {
        self.size = Size::new(w, h);
        self.input(Input::Resized { size: self.size, scale: self.scale });
    }

    /// Sends raw input and draws one frame.
    pub fn input(&mut self, i: Input) {
        if let Input::Resized { size, scale } = i {
            (self.size, self.scale) = (size, scale);
        }
        self.ui.input(&mut self.state, self.now, i);
        self.frame();
    }
    /// Draws one frame without advancing time.
    pub fn frame(&mut self) {
        while let Some(j) = self.jobs.next() {
            let state = &mut self.state;
            self.ui.with_cx(self.now, |cx| j(state, cx));
            self.ui.invalidate();
        }
        self.ui.frame(&mut self.state, self.now);
        self.commands.extend(self.ui.take_commands());
    }
    /// Lets `seconds` pass at 60 frames per second.
    pub fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0).ceil() as usize {
            self.now += 1.0 / 60.0;
            self.frame();
        }
    }
    /// Lets `seconds` pass at once and draws one frame, for other frame rates than that of
    /// [`Harness::run`].
    pub fn step(&mut self, seconds: f64) {
        self.now += seconds;
        self.frame();
    }
    /// Runs until nothing moves any more, except for what never stops, such as a
    /// [`spinner`](crate::spinner()). Returns the seconds it took.
    ///
    /// # Panics
    ///
    /// If the interface is still animating after 10 seconds.
    pub fn settle(&mut self) -> f64 {
        let start = self.now;
        self.frame();
        while self.ui.is_moving() {
            assert!(self.now - start < 10.0, "the interface never comes to rest");
            self.run(1.0 / 60.0);
        }
        self.now - start
    }
    /// Whether the interface wants to draw again right away.
    pub fn is_animating(&self) -> bool {
        self.ui.needs_frame()
    }
    /// Waits for a background task to report back.
    pub fn wait_for_job(&mut self) {
        if let Ok(j) = self.jobs.wait(PATIENCE) {
            self.with_cx(j);
        }
    }
    /// Waits for background work until `done` says that its result has arrived. Real time
    /// passes, but none of the interface's own: use [`Harness::run`] for timers.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # #[derive(Default)] struct App { answer: Option<u32> }
    /// # fn view(_: &App, _: &ViewCx) -> El<App> { spinner().el() }
    /// let mut h = Harness::new(App::default(), view);
    /// h.with_cx(|_, cx| cx.spawn(|| 6 * 7, |app: &mut App, n, _| app.answer = Some(n)));
    /// h.wait_until(|app| app.answer.is_some());
    /// ```
    ///
    /// # Panics
    ///
    /// If nothing more happens for 10 seconds.
    #[track_caller]
    pub fn wait_until(&mut self, done: impl Fn(&S) -> bool) {
        while !done(&self.state) {
            let j = self.jobs.wait(PATIENCE).expect("what the test waits for never happened");
            self.with_cx(j);
        }
    }
    /// The time in the test in seconds, which only moves when told to.
    pub fn now(&self) -> f64 {
        self.now
    }

    // ---- pointer -------------------------------------------------------------

    /// Moves the pointer.
    pub fn move_to(&mut self, p: Point) {
        self.input(Input::PointerMoved(p));
    }
    /// Presses the primary button where the pointer is.
    pub fn press(&mut self) {
        self.input(Input::PointerButton { button: PointerButton::Primary, pressed: true });
    }
    /// Releases the primary button.
    pub fn release(&mut self) {
        self.input(Input::PointerButton { button: PointerButton::Primary, pressed: false });
    }
    /// Clicks and lets things settle.
    pub fn click(&mut self, p: Point) {
        // Separate clicks must not count as a double click.
        self.now += 1.0;
        self.move_to(p);
        self.press();
        self.run(0.05);
        self.release();
        self.settle();
    }
    /// Clicks twice and lets things settle.
    pub fn double_click(&mut self, p: Point) {
        self.now += 1.0;
        self.move_to(p);
        for _ in 0..2 {
            self.press();
            self.release();
            self.run(0.05);
        }
        self.settle();
    }
    /// Clicks with the secondary button and lets things settle.
    pub fn right_click(&mut self, p: Point) {
        self.now += 1.0;
        self.move_to(p);
        self.input(Input::PointerButton { button: PointerButton::Secondary, pressed: true });
        self.input(Input::PointerButton { button: PointerButton::Secondary, pressed: false });
        self.settle();
    }
    /// Clicks with the wheel, which pastes the primary selection on Linux.
    pub fn middle_click(&mut self, p: Point) {
        self.now += 1.0;
        self.move_to(p);
        self.input(Input::PointerButton { button: PointerButton::Middle, pressed: true });
        self.input(Input::PointerButton { button: PointerButton::Middle, pressed: false });
        self.settle();
    }
    /// Drags in ten steps and lets things settle.
    pub fn drag(&mut self, from: Point, to: Point) {
        self.now += 1.0;
        self.move_to(from);
        self.press();
        for i in 1..=10 {
            self.move_to(from.lerp(to, i as f32 / 10.0));
            self.run(1.0 / 60.0);
        }
        self.release();
        self.settle();
    }
    /// Turns the wheel over `p`. Negative values reveal content further down.
    pub fn wheel(&mut self, p: Point, dy: f32) {
        self.move_to(p);
        self.input(Input::Wheel { delta: pt(0.0, dy), precise: false, phase: WheelPhase::Moved });
        self.settle();
    }
    /// Drags a finger across a touch screen.
    pub fn swipe(&mut self, from: Point, to: Point, seconds: f64) {
        self.input(Input::Touch { id: 1, phase: TouchPhase::Down, pos: from });
        let n = (seconds * 60.0).ceil().max(1.0);
        for i in 1..=n as usize {
            self.run(1.0 / 60.0);
            self.input(Input::Touch { id: 1, phase: TouchPhase::Move, pos: from.lerp(to, i as f32 / n as f32) });
        }
        self.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: to });
    }

    // ---- files ---------------------------------------------------------------

    /// The dialog for files that is open, for example after a click on "Open…".
    ///
    /// ```
    /// use liquid_rust::*;
    ///
    /// fn view(app: &String, _: &ViewCx) -> El<String> {
    ///     let open = |_: &mut String, cx: &mut Cx| {
    ///         let pictures = FileDialog::new().filter("Pictures", ["png"]);
    ///         cx.pick_file(pictures, |app: &mut String, path, _| *app = path.display().to_string());
    ///     };
    ///     column((button("Open…").on_press(open), text(app))).el()
    /// }
    ///
    /// let mut h = Harness::new(String::new(), view);
    /// h.click_label("Open…");
    /// assert_eq!(h.file_dialog().unwrap().filters[0].0, "Pictures");
    /// h.choose_files(["cat.png"]);
    /// assert!(h.exists("cat.png"));
    /// ```
    pub fn file_dialog(&self) -> Option<&FileDialog> {
        self.ui.core.asking.next.as_ref().map(|(dialog, _)| dialog)
    }
    /// Answers the [dialog](Self::file_dialog) that is open with these files. None at all cancel
    /// it. The files need not be there.
    ///
    /// # Panics
    ///
    /// If no dialog is open.
    #[track_caller]
    pub fn choose_files<P: Into<PathBuf>>(&mut self, files: impl IntoIterator<Item = P>) {
        let (_, chosen) = self.ui.core.asking.next.take().expect("a dialog for files is open");
        chosen(files.into_iter().map(Into::into).collect());
        self.frame();
    }

    // ---- keyboard ------------------------------------------------------------

    /// Presses and releases a key while others are held.
    pub fn key_with(&mut self, k: NamedKey, mods: Modifiers) {
        let text = match k {
            NamedKey::Space => Some(" ".to_owned()),
            _ => None,
        };
        self.send_key(KeyEvent { key: Key::Named(k), text, mods, repeat: false });
    }
    /// Presses and releases a key. Animations go on afterwards: see [`settle`](Harness::settle).
    pub fn key(&mut self, k: NamedKey) {
        self.key_with(k, Modifiers::NONE);
    }
    fn send_key(&mut self, e: KeyEvent) {
        // The keys that are held with it are keys as well.
        let Modifiers { shift, ctrl, alt, meta } = e.mods;
        let all = [(ctrl, NamedKey::Control), (alt, NamedKey::Alt), (shift, NamedKey::Shift), (meta, NamedKey::Super)];
        let held = |k| KeyEvent { key: Key::Named(k), text: None, mods: Modifiers::NONE, repeat: false };
        let held: Vec<_> = all.into_iter().filter(|(on, _)| *on).map(|(_, k)| held(k)).collect();
        for k in &held {
            self.input(Input::Key { event: k.clone(), pressed: true });
        }
        self.input(Input::Modifiers(e.mods));
        self.input(Input::Key { event: e.clone(), pressed: true });
        self.input(Input::Key { event: e, pressed: false });
        for event in held {
            self.input(Input::Key { event, pressed: false });
        }
        self.input(Input::Modifiers(Modifiers::NONE));
    }
    /// Presses a combination such as `"cmd+a"`.
    ///
    /// # Panics
    ///
    /// If `s` is not a [`Shortcut`].
    pub fn shortcut(&mut self, s: &str) {
        let s = Shortcut::parse(s).expect("valid shortcut");
        self.send_key(KeyEvent { key: s.key, text: None, mods: s.mods, repeat: false });
    }
    /// Types text one character at a time. Animations go on afterwards: see
    /// [`settle`](Harness::settle).
    pub fn type_text(&mut self, t: &str) {
        for c in t.chars() {
            let key = match c {
                ' ' => Key::Named(NamedKey::Space),
                '\n' => Key::Named(NamedKey::Enter),
                _ => Key::Character(c.to_string().into()),
            };
            let e = KeyEvent { key, text: Some(c.to_string()), mods: Modifiers::NONE, repeat: false };
            self.input(Input::Key { event: e.clone(), pressed: true });
            self.input(Input::Key { event: e, pressed: false });
        }
    }
    /// Sends what an input method would.
    pub fn ime(&mut self, e: ImeEvent) {
        self.input(Input::Ime(e));
    }
    /// Where text is being edited, as the system's input method is told.
    pub fn ime_area(&self) -> Option<Rect> {
        self.ui.core.ime_area
    }
    /// The text in the clipboard, which belongs to the test alone.
    pub fn clipboard(&mut self) -> Option<String> {
        self.ui.with_cx(self.now, |cx| cx.clipboard())
    }
    /// Puts a text into the clipboard of the test.
    pub fn set_clipboard(&mut self, t: &str) {
        self.ui.with_cx(self.now, |cx| cx.set_clipboard(t));
    }
    /// What a middle click would paste. Always `None` on Windows and macOS, which have no
    /// primary selection.
    pub fn primary_selection(&self) -> Option<String> {
        self.ui.core.clipboard.primary()
    }
    /// Pretends that text was selected in another window.
    pub fn set_primary_selection(&mut self, t: &str) {
        self.ui.core.clipboard.set_primary(t);
    }

    // ---- queries -------------------------------------------------------------

    /// Everything that assistive technology is told, including the runs of text inside
    /// fields.
    pub fn access_tree(&self) -> accesskit::TreeUpdate {
        self.ui.access_tree("")
    }
    /// All elements visible to assistive technology, in reading order.
    pub fn nodes(&self) -> Vec<Found> {
        let tree = self.access_tree();
        let k = self.scale as f64;
        tree.nodes
            .into_iter()
            // Pieces of the text of an element, rather than elements.
            .filter(|(_, n)| n.role() != accesskit::Role::TextRun)
            .map(|(id, n)| {
                let b = n.bounds().unwrap_or_default();
                Found {
                    id,
                    label: n.label().map(|s| s.to_string()).unwrap_or_default(),
                    value: n.value().map(|s| s.to_string()),
                    role: n.role(),
                    rect: rect(
                        (b.x0 / k) as f32,
                        (b.y0 / k) as f32,
                        ((b.x1 - b.x0) / k) as f32,
                        ((b.y1 - b.y0) / k) as f32,
                    ),
                    focused: id == tree.focus,
                    node: n,
                }
            })
            .collect()
    }
    /// The first element with this label or text.
    pub fn find(&self, label: &str) -> Option<Found> {
        self.nodes().into_iter().find(|n| n.label == label || n.value.as_deref() == Some(label))
    }
    /// Like [`Harness::find`], but fails the test with a list of what is there.
    pub fn get(&self, label: &str) -> Found {
        self.find(label).unwrap_or_else(|| {
            let all: Vec<_> =
                self.nodes().iter().map(|n| format!("{:?} {:?} {:?}", n.role, n.label, n.value)).collect();
            panic!("nothing is labelled {label:?}; found:\n{}", all.join("\n"))
        })
    }
    /// Whether something has this label or text.
    pub fn exists(&self, label: &str) -> bool {
        self.find(label).is_some()
    }
    /// The focused element, if any.
    pub fn focused(&self) -> Option<Found> {
        self.nodes().into_iter().find(|n| n.focused && n.role != accesskit::Role::Window)
    }
    /// Clicks the middle of the element with this label. If that is on a panel that is still
    /// opening, or beneath one that is closing, time goes on until it can be clicked.
    ///
    /// # Panics
    ///
    /// If there is no such element, or if it still cannot be clicked after 2 seconds.
    pub fn click_label(&mut self, label: &str) {
        let start = self.now;
        loop {
            let at = self.get(label);
            let p = at.rect.center();
            let Some(why) = self.ui.obstacle(at.id, p) else { return self.click(p) };
            assert!(self.now - start < 2.0, "{label:?} cannot be clicked, because {why}");
            self.run(1.0 / 60.0);
        }
    }
    /// Asks for an action the way a screen reader does, on the element with this label.
    pub fn access(&mut self, label: &str, action: accesskit::Action, data: Option<accesskit::ActionData>) {
        let target_node = self.get(label).id;
        let target_tree = accesskit::TreeId::ROOT;
        self.input(Input::Access(accesskit::ActionRequest { action, target_tree, target_node, data }));
        self.settle();
    }

    // ---- pixels --------------------------------------------------------------

    /// What the current frame consists of, back to front, for following motion without
    /// having to render it.
    #[doc(hidden)]
    pub fn drawn(&self) -> Vec<crate::Drawn> {
        self.ui.scene().drawn()
    }

    /// What is wrong with the interface behind the scenes, for tests that use it at random.
    #[doc(hidden)]
    pub fn faults(&self) -> Vec<String> {
        self.ui.faults()
    }
    #[doc(hidden)]
    pub fn offsets(&self) -> Vec<Point> {
        self.ui.offsets()
    }
    /// The number of overlays that the user can close.
    #[doc(hidden)]
    pub fn open_overlays(&self) -> usize {
        self.ui.open_overlays()
    }
    /// Whether fingers or a pressed button hold something.
    #[doc(hidden)]
    pub fn is_held(&self) -> bool {
        self.ui.is_held()
    }

    /// A new window with the same view, size and settings, which nobody has used yet.
    #[doc(hidden)]
    pub fn unused(&self, state: S) -> Self {
        let (proxy, jobs) = Proxy::new(Arc::new(|| {}));
        let mut ui = Ui::new(self.ui.view(), TEXT.with(Rc::clone), proxy, Clipboard::local());
        ui.core.system = self.ui.core.system.clone();
        ui.apply_settings(self.ui.core.settings.clone());
        let mut h = Harness { state, ui, jobs, now: 0.0, size: self.size, scale: self.scale, commands: Vec::new() };
        h.resize(self.size.w, self.size.h);
        h
    }

    /// Renders the current frame. Needs a graphics adapter; software ones will do.
    pub fn render(&mut self) -> Pixels {
        self.with_renderer(|r, scene, (w, h), k, clear| r.render_to_image(scene, w, h, k, clear))
    }
    /// What is behind the text and the icons that are on glass, to measure whether they can be
    /// read. Also says how many things are beneath the first body of glass.
    #[doc(hidden)]
    pub fn render_behind_ink(&mut self) -> (Pixels, usize) {
        let (bare, beneath) = self.ui.scene().without_ink();
        (self.with_renderer(|r, _, (w, h), k, clear| r.render_to_image(&bare, w, h, k, clear)), beneath)
    }
    /// Draws the whole frame and returns what that cost.
    pub fn draw(&mut self) -> FrameStats {
        self.with_renderer(|r, _, _, _, _| {
            r.forget_frame();
            Ok(())
        });
        self.draw_changes()
    }
    /// Draws the way a window does, which is only what has changed since the last time, and
    /// returns what that cost.
    pub fn draw_changes(&mut self) -> FrameStats {
        self.with_renderer(|r, scene, (w, h), k, clear| r.render_offscreen(scene, w, h, k, clear))
    }
    fn with_renderer<T>(
        &self,
        f: impl FnOnce(&mut Renderer, &Scene, (u32, u32), f32, Color) -> Result<T, GpuError>,
    ) -> T {
        let px = |v: f32| (v * self.scale).round() as u32;
        RENDERER.with(|r| {
            let mut r = r.borrow_mut();
            let r = r
                .get_or_insert_with(|| ManuallyDrop::new(Renderer::new(&Gpu::headless().expect("a graphics adapter"))));
            let size = (px(self.size.w), px(self.size.h));
            f(r, self.ui.scene(), size, self.scale, self.ui.background()).expect("rendering works")
        })
    }
    /// How long the processor needed to prepare the last frame for the graphics card.
    #[doc(hidden)]
    pub fn preparing(&self) -> std::time::Duration {
        RENDERER.with(|r| r.borrow().as_ref().map(|r| r.preparing()).unwrap_or_default())
    }
    /// What the last rendered frame cost.
    pub fn stats(&self) -> FrameStats {
        RENDERER.with(|r| r.borrow().as_ref().map(|r| r.stats()).unwrap_or_default())
    }
    /// What the interface has done since the last call, to find out why something takes long.
    /// The numbers are the same each time, unlike the times.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// let rows = |n: &usize, _: &ViewCx| lazy_list(*n, |_, i| text(format!("Row {i}"))).el();
    /// let mut h = Harness::new(1_000_000, rows);
    /// assert!(h.work().built < 200);
    /// ```
    pub fn work(&mut self) -> Work {
        let shaped = std::mem::take(&mut self.ui.core.text.borrow_mut().shaped);
        Work { shaped, ..std::mem::take(&mut self.ui.core.work) }
    }
    /// Changes the app's state from outside and shows the result.
    pub fn update<R>(&mut self, f: impl FnOnce(&mut S) -> R) -> R {
        let r = f(&mut self.state);
        self.ui.invalidate();
        self.frame();
        r
    }
    /// Runs a callback of the app, such as the one given to
    /// [`App::on_start`](crate::App::on_start), and shows the result.
    pub fn with_cx<R>(&mut self, f: impl FnOnce(&mut S, &mut Cx) -> R) -> R {
        let state = &mut self.state;
        let r = self.ui.with_cx(self.now, |cx| f(state, cx));
        self.ui.invalidate();
        self.frame();
        r
    }
    /// Renders to `out/<name>.png` next to your project's `Cargo.lock`, and returns the
    /// pixels.
    pub fn screenshot(&mut self, name: &str) -> Pixels {
        let p = self.render();
        let here = std::env::current_dir().unwrap_or_default();
        let project = here.ancestors().find(|d| d.join("Cargo.lock").exists()).unwrap_or(&here);
        let file = project.join("out").join(format!("{name}.png"));
        if let Err(e) = p.save_png(&file) {
            eprintln!("could not save {}: {e}", file.display());
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{View, button, column, lazy_list, text};

    type Names = Vec<&'static str>;
    type ViewOf<S> = crate::ui::ViewFn<S>;

    #[test]
    fn inputs_that_arrive_together_see_the_result_of_the_one_before() {
        let delete = |names: &Names, i: usize| {
            let remove = move |n: &mut Names, _: &mut Cx| {
                n.remove(i);
            };
            button(names[i]).on_press(remove).el()
        };
        let rows = move |n: &Names, _: &ViewCx| column((0..n.len()).map(|i| delete(n, i)).collect::<Vec<_>>()).el();
        let lazy = move |n: &Names, _: &ViewCx| lazy_list(n.len(), move |n: &Names, i| delete(n, i)).el();
        let views: [ViewOf<Names>; 2] = [Rc::new(rows), Rc::new(lazy)];
        let enter = KeyEvent { key: Key::Named(NamedKey::Enter), text: None, mods: Modifiers::NONE, repeat: false };
        for view in views {
            let mut h = Harness::with_size(vec!["a", "b", "c"], 200.0, 300.0, move |s, cx| view(s, cx));
            // Handled one after the other, before the window gets to draw.
            let send = |h: &mut Harness<Names>, inputs: &[Input]| {
                for i in inputs {
                    h.ui.input(&mut h.state, h.now, i.clone());
                }
                assert!(h.is_animating(), "the last result has yet to be shown");
                h.settle();
            };
            let mouse = |pressed| Input::PointerButton { button: PointerButton::Primary, pressed };
            let p = h.get("c").rect.center();
            h.move_to(p);
            send(&mut h, &[mouse(true), mouse(false), mouse(true), mouse(false)]);
            assert_eq!(h.state, ["a", "b"], "nothing is left at the second click");
            let pos = h.get("b").rect.center();
            let touch = |phase| Input::Touch { id: 1, phase, pos };
            use TouchPhase::{Down, Up};
            send(&mut h, &[touch(Down), touch(Up), touch(Down), touch(Up)]);
            assert_eq!(h.state, ["a"]);
            let target_node = h.get("a").id;
            let press = accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node,
                data: None,
            };
            send(&mut h, &[Input::Access(press.clone()), Input::Access(press)]);
            assert!(h.state.is_empty());
        }
        let last = move |n: &Names, _: &ViewCx| match n.len() {
            0 => text("empty").el(),
            i => delete(n, i - 1).key("last"),
        };
        let mut h = Harness::new(vec!["a", "b"], last);
        h.key(NamedKey::Tab);
        for _ in 0..3 {
            h.ui.input(&mut h.state, h.now, Input::Key { event: enter.clone(), pressed: true });
        }
        assert!(h.state.is_empty());
        h.settle();
        assert!(h.exists("empty"));
    }

    #[test]
    fn work_that_arrives_after_a_long_pause_starts_timers_from_now() {
        let mut h = Harness::with_size(0, 300.0, 200.0, |_, _| text("x").el());
        h.settle();
        let p = h.ui.with_cx(0.0, |cx| cx.proxy::<i32>());
        h.now += 3600.0;
        p.update(|_, cx| cx.after(5.0, |n: &mut i32, _| *n = 1));
        h.frame();
        h.run(4.0);
        assert_eq!(h.state, 0);
        h.ui.core.changed = false;
        h.run(1.1);
        assert_eq!(h.state, 1);
        assert!(h.ui.core.changed, "other windows hear about it");
    }

    #[test]
    fn what_cannot_work_is_said_once() {
        use crate::{table, table_column};
        let view = |s: &Option<crate::TableSort>, _: &ViewCx| {
            let columns = [table_column("Name", |_: &_, _| text("Ada"))];
            let sort = crate::Binding::new(*s, |s: &mut Option<crate::TableSort>, v, _| *s = v);
            let into = text("Drop here").on_drop(|_: &mut Option<crate::TableSort>, _: String, _| {});
            column((text("Drag me").draggable("a &str"), into, table(columns, 1).label("People").sort(sort))).el()
        };
        let mut h = Harness::new(None, view);
        for _ in 0..2 {
            h.update(|_| {});
            h.drag(h.get("Drag me").rect.center(), h.get("Drop here").rect.center());
            h.settle();
        }
        let said = &h.ui.core.mistakes;
        assert_eq!(said.len(), 2);
        assert!(said[0].contains(r#""People" is .sortable()"#) && said[1].contains("`&str`"), "{said:?}");
    }
}
