//! The app that is operated. It says what happens to it on its standard output, one name and
//! value in each line, and does what it reads from its standard input.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Display;
use std::io::BufRead;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use liquid_rust::*;

pub const TITLE: &str = "Desktop test";
pub const OTHER: &str = "Another window";

#[derive(Default)]
struct State {
    clicks: u32,
    level: f32,
    text: String,
    offset: Rc<Cell<Point>>,
    shortcut: String,
    removed: String,
    /// Draw all the time.
    moves: bool,
    /// What to say once this is on the screen.
    drawn: String,
    /// How often an item of the menu bar was chosen, and the one with a shortcut.
    chosen: u32,
    counted: u32,
    /// Do not let the main window close.
    stays: bool,
    asked: u32,
}

thread_local!(static TOLD: RefCell<HashMap<String, String>> = RefCell::default());

/// Says a value if it has changed.
pub fn tell(name: &str, value: impl Display) {
    let value = value.to_string();
    let before = TOLD.with_borrow_mut(|t| t.insert(name.to_owned(), value.clone()));
    if before.as_ref() != Some(&value) {
        println!("{name} {value}");
    }
}

/// Says where on the window its content is.
struct Spot(&'static str);
impl<S: 'static> Widget<S> for Spot {
    type State = ();
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        tell(self.0, format_args!("{} {} {} {}", r.x, r.y, r.w, r.h));
        cx.paint_children();
    }
    fn event(&mut self, _: &mut (), _: &mut EventCx<S>, e: &Event) {
        match e {
            // Sent up from an element that gets the focus.
            Event::ScrollIntoView(_) => tell("focus", self.0),
            Event::PointerEnter => tell("pointer", self.0),
            Event::PointerLeave if TOLD.with_borrow(|t| t.get("pointer").is_some_and(|p| p == self.0)) => {
                tell("pointer", "elsewhere");
            }
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}
fn spot<S: 'static>(name: &'static str, v: impl View<S>) -> El<S> {
    El::with_children(Spot(name), vec![v.el()])
}

/// Says which events arrive, and counts the frames.
struct Probe {
    moves: bool,
    drawn: String,
    offset: Rc<Cell<Point>>,
}
impl<S: 'static> Widget<S> for Probe {
    type State = u32;
    fn build(&mut self, _: &mut u32, cx: &mut BuildCx<S>) {
        // The first time, there is no window yet.
        static EARLY: Once = Once::new();
        let app = cx.cx().proxy::<S>();
        EARLY.call_once(|| drop(std::thread::spawn(move || app.update(|_, _| tell("early", true)))));
    }
    fn layout(&mut self, _: &mut u32, _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, frames: &mut u32, cx: &mut PaintCx<S>) {
        *frames += 1;
        tell("frames", *frames);
        tell("drawn", &self.drawn);
        tell("scale", cx.scale_factor());
        tell("offset", format_args!("{} {}", self.offset.get().x, self.offset.get().y));
        let r = cx.bounds();
        let tint = cx.env().tint;
        cx.scene.stroke(r, 8.0, 1.0, tint);
        if self.moves {
            let along = (*frames % 100) as f32 / 100.0 * (r.w - 20.0);
            cx.scene.fill(rect(r.x + along, r.y + 4.0, 20.0, 4.0), 2.0, tint);
            cx.request_endless_frame();
        }
    }
    fn event(&mut self, _: &mut u32, cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerDown(p) => {
                tell("focus", "probe");
                println!("pressed {:?} {}", p.button, p.clicks);
                cx.focus();
                cx.stop();
            }
            Event::PointerUp(p) => println!("released {:?}", p.button),
            // Together with the time, since the same may happen again.
            Event::Wheel(w) => {
                // Adding nothing turns -0 into 0.
                let (x, y) = (w.delta.x + 0.0, w.delta.y + 0.0);
                println!("wheel {:?} {} {x} {y} {:?}", w.phase, w.precise, w.mods);
                cx.stop();
            }
            Event::KeyDown(k) => {
                println!("key {:?} {:?} {:?}{}", k.key, k.text, k.mods, if k.repeat { " again" } else { "" });
            }
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

fn view(app: &State, cx: &ViewCx) -> El<State> {
    tell("size", format_args!("{} {}", cx.size.w, cx.size.h));
    tell("maximized", cx.maximized);
    tell("active", cx.active);
    tell("dark", cx.theme.is_dark());
    tell("clicks", app.clicks);
    tell("level", app.level);
    tell("text", &app.text);
    tell("shortcut", &app.shortcut);
    tell("removed", &app.removed);
    tell("chosen", app.chosen);
    tell("counted", app.counted);
    tell("asked", app.asked);
    let bar = row((spot("title", text(TITLE).headline()), spacer(), spot("controls", window_controls())));
    let lines = column((0..200).map(|i| text(format!("Line {i}"))));
    let far = row((0..60).map(|i| text(format!("{i}")).width(40.0)));
    let rows = lazy_list(3, |_: &State, i| list_row(format!("Row {i}"))).swipe_actions(|_, i| {
        let remove = move |app: &mut State, _: &mut Cx| app.removed = format!("row {i}");
        [swipe_action(icons::TRASH, "Delete").destructive().on_press(remove)]
    });
    let shortcut = |keys: &'static str| move |app: &mut State, _: &mut Cx| app.shortcut = keys.into();
    let controls = column((
        spot("button", button("Click").on_press(|app: &mut State, _| app.clicks += 1)),
        spot("slider", slider(0.0..=1.0, bind!(app.level)).width(200.0)),
        spot(
            "field",
            text_field(bind!(app.text)).label("Text").on_focus_change(|_, on, _| tell("editing", on)).width(200.0),
        ),
        spot("sideways", scroll(far).horizontal().width(200.0).height(30.0)),
        spot("rows", rows.height(120.0).width(200.0)),
    ));
    let probe = Probe { moves: app.moves, drawn: app.drawn.clone(), offset: app.offset.clone() };
    let content = row((
        controls.gap(14.0),
        spot("list", scroll(lines).offset_into(app.offset.clone()).width(140.0).fill_height()),
        spot("probe", probe.el()).flex(1.0),
    ));
    let all = column((
        // Only there because it belongs to the screen. In the window it would be in the way.
        cfg!(target_os = "macos").then(|| menu_bar(menus(app))),
        window_drag_area(bar.padding(8.0).padding((if cfg!(target_os = "macos") { 78.0 } else { 0.0 }, 0.0))),
        content.gap(14.0).items(Align::Stretch).padding(14.0).flex(1.0),
    ));
    window_frame(all.items(Align::Stretch))
        .el()
        .shortcut("cmd+k", shortcut("cmd+k"))
        .shortcut("alt+j", shortcut("alt+j"))
        .shortcut("cmd+shift+1", shortcut("cmd+shift+1"))
}
impl_view!(Probe);

fn menus(app: &State) -> [(&'static str, Menu<State>); 3] {
    let count = |app: &mut State, _: &mut Cx| app.counted += 1;
    let more = menu([menu_item("Inside").on_select(|app: &mut State, _| app.chosen += 10)]);
    let file = menu([
        menu_item("Count").icon(icons::PLUS).shortcut("cmd+j").on_select(count),
        menu_item("Pale").icon(icons::TRASH).disabled(true),
        menu_separator(),
        menu_item("More").submenu(more),
    ]);
    let view = menu([
        menu_item(format!("Choose, done {} times", app.chosen)).on_select(|app: &mut State, _| app.chosen += 1),
        menu_item("Often").checked(app.chosen > 0),
        menu_header("Speed"),
        menu_item("Moves").selected(app.moves),
        menu_item("Rests").selected(!app.moves),
    ]);
    [("File", file), ("Edit", edit_menu()), ("View", view)]
}

/// Says which keys arrive in the other window.
struct Ear;
impl<S: 'static> Widget<S> for Ear {
    type State = ();
    fn event(&mut self, _: &mut (), _: &mut EventCx<S>, e: &Event) {
        if let Event::KeyDown(k) = e {
            println!("heard {:?} {:?}", k.key, k.mods);
        }
    }
}

fn other(app: &State, cx: &ViewCx) -> El<State> {
    tell("other active", cx.active);
    El::with_children(Ear, vec![text(format!("{} clicks", app.clicks)).center()])
}

/// Does what the test asks for.
fn obey(app: &mut State, cx: &mut Cx, line: &str) {
    match line {
        "move" => app.moves = true,
        "rest" => app.moves = false,
        "open" => cx.open_window("other"),
        "close" => cx.close_window(),
        "full screen" => cx.command(Command::ToggleFullscreen),
        "quit" => cx.quit(),
        "hurry" => {
            // For a while, there is always one more update than are done.
            let app = cx.proxy::<State>();
            std::thread::spawn(move || {
                let (waiting, start) = (Arc::new(AtomicU32::new(0)), Instant::now());
                while start.elapsed() < Duration::from_secs(8) {
                    if waiting.load(Ordering::Relaxed) < 1000 {
                        waiting.fetch_add(1, Ordering::Relaxed);
                        let done = waiting.clone();
                        app.update(move |_, _| {
                            std::thread::sleep(Duration::from_micros(50));
                            done.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                }
                app.update(|_, _| tell("calm", true));
            });
        }
        #[cfg(target_os = "macos")]
        "look" => crate::system::tell_windows(),
        #[cfg(target_os = "macos")]
        "restore" => crate::system::restore_window(),
        #[cfg(target_os = "macos")]
        "menus" => crate::system::tell_menus(),
        "stay" => app.stays = true,
        "go" => app.stays = false,
        _ => match line.split_once(' ') {
            Some(("save", folder)) => {
                let dialog = FileDialog::new().title("A wish").filter("Text", ["txt"]).folder(folder).name("wish.txt");
                cx.save_file(dialog, |_: &mut State, path, _| tell("saves", path.display()));
            }
            Some(("text", t)) => app.text = t.into(),
            Some(("link", t)) => cx.open_url(t),
            Some(("draw", t)) => app.drawn = t.into(),
            #[cfg(target_os = "macos")]
            Some(("choose", t)) => crate::system::choose(t),
            Some(("echo", t)) => println!("echo {t}"),
            _ => panic!("the test asks for something unknown: {line}"),
        },
    }
}

/// Says what the toolkit notes about the menu bar of macOS.
struct Notes;
impl log::Log for Notes {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target().starts_with("liquid_rust")
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            println!("note {}", r.args());
        }
    }
    fn flush(&self) {}
}

/// Runs the app, which keeps the places of its windows in `file`.
pub fn run(file: &str) {
    log::set_logger(&Notes).expect("there is no other");
    log::set_max_level(log::LevelFilter::Debug);
    let options = WindowOptions { title: OTHER.into(), size: size(320.0, 240.0), ..Default::default() };
    let start = |_: &mut State, cx: &mut Cx| {
        let app = cx.proxy::<State>();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                app.update(move |app, cx| obey(app, cx, &line));
            }
            // The test is gone.
            app.update(|_, cx| cx.quit());
        });
    };
    let app = App::new(State::default(), view).title(TITLE).size(720.0, 480.0).integrated_title_bar();
    let app = app.window("other", options, other).remember_windows(file).on_start(start);
    let may_close = |app: &mut State, _: &mut Cx| {
        app.asked += 1;
        !app.stays
    };
    app.on_close(may_close).on_quit(|_| tell("quit", true)).run().expect("the app runs");
}
