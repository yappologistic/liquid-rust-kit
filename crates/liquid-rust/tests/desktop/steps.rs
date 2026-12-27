//! What a person does, step by step, and what has to come of it.

use std::time::{Duration, Instant};

use liquid_rust::PointerButton::{Primary, Secondary};

use crate::app::{OTHER, TITLE};
use crate::running::{Key, Result, Running, Seen, expect, until};
use crate::system::Desktop;

/// Command on macOS, Control elsewhere.
const COMMAND: Key = if cfg!(target_os = "macos") { Key::Meta } else { Key::Control };
const MAC: bool = cfg!(target_os = "macos");

struct Test {
    desk: Desktop,
    app: Running,
    failed: u32,
}

/// Returns whether anything went wrong.
pub fn run() -> bool {
    let places = std::env::temp_dir().join(format!("liquid-desktop-{}", std::process::id()));
    let app = Running::start(&places);
    let mut t = Test { desk: Desktop::open(), app, failed: 0 };
    t.step("opens", Test::opens);
    if t.failed > 0 {
        return true;
    }
    t.step("clicks", Test::clicks);
    t.step("drags", Test::drags);
    t.step("turns the wheel", Test::wheel);
    t.step("swipes a row away", Test::swipes);
    t.step("types", Test::types);
    t.step("uses shortcuts", Test::shortcuts);
    t.step("copies and pastes", Test::clipboard);
    if MAC {
        t.step("shows its menus at the top of the screen", Test::menu_bar);
        t.step("uses the shortcuts of the menu bar once", Test::menu_shortcuts);
        t.step("edits text from the menu bar", Test::menu_edits);
        t.step("chooses from the menu bar with the mouse", Test::menu_click);
        t.step("asks before it quits", Test::quits);
    }
    t.step("asks where to save a file", Test::saves);
    if cfg!(target_os = "linux") {
        t.step("opens a link", Test::link);
    }
    t.step("forgets keys that are let go elsewhere", Test::leaves_with_a_key);
    t.step("moves the window", Test::moves_window);
    t.step("resizes the window", Test::resizes_window);
    t.step("maximises the window", Test::maximises);
    t.step("opens the menu of the window", Test::window_menu);
    t.step("rests while minimised", Test::minimises);
    t.step("listens while threads send updates", Test::hurry);
    t.step("fills the screen", Test::full_screen);
    t.step("follows light and dark", Test::dark);
    t.step("opens a second window", Test::second_window);
    t.step("comes back where it was", |t| t.comes_back(&places));
    t.step("listens after the main window has closed", Test::loses_the_main_window);
    t.desk.photo("desktop");
    let _ = std::fs::remove_file(places);
    println!("{} steps failed", t.failed);
    t.failed > 0
}

impl Test {
    fn step(&mut self, name: &str, f: impl FnOnce(&mut Test) -> Result) {
        let (start, mark) = (std::time::Instant::now(), self.app.mark());
        let r = f(self);
        let r = r.and_then(|_| if self.app.is_running() { Ok(()) } else { Err("the app is gone".into()) });
        let time = start.elapsed().as_secs_f32();
        match r {
            Ok(()) => println!("ok      {time:4.1} s  {name}"),
            Err(e) => {
                println!("FAILED  {time:4.1} s  {name}: {e}");
                println!("        the app said last: {}", self.app.last().join(" | "));
                for n in self.app.since(mark, "note") {
                    println!("        the toolkit noted: {n}");
                }
                self.desk.photo(&format!("desktop-failed-{}", name.replace(' ', "-")));
                self.failed += 1;
                // The next step starts with nothing held.
                self.desk.release_all();
            }
        }
    }

    fn look(&mut self, title: &str) -> Option<Seen> {
        self.desk.look(&mut self.app, title)
    }
    /// The main window, once it is as `f` says.
    fn window(&mut self, what: &str, f: impl Fn(&Seen) -> bool) -> Result<Seen> {
        let mut last = None;
        until(what, || {
            last = self.look(TITLE);
            last.filter(&f)
        })
        .map_err(|e| format!("{e}, but it is {last:?}"))
    }
    /// Where on the screen a part of the main window is that the app has told about. `x` and `y`
    /// go from 0 to 1.
    fn place(&mut self, name: &str, x: f64, y: f64) -> Result<(f64, f64)> {
        until("the window manager to let go of the pointer", || self.desk.is_free().then_some(()))?;
        self.app.draw()?;
        let s = self.window("the window to be there", |s| !s.minimized)?;
        let [left, top, w, h] = self.app.numbers(name)?;
        Ok((s.x + (left + w * x) * s.scale, s.y + (top + h * y) * s.scale))
    }
    fn point_at(&mut self, name: &str, x: f64, y: f64) -> Result {
        let at = self.place(name, x, y)?;
        // A window that moved under the pointer may have left it where it should go now, and
        // then winit says nothing.
        self.desk.point_at(at.0 - 1.0, at.1);
        self.desk.point_at(at.0, at.1);
        self.app.wait("pointer", name)
    }
    fn click(&mut self, name: &str) -> Result {
        self.point_at(name, 0.5, 0.5)?;
        self.desk.click(Primary);
        Ok(())
    }
    /// No faster than a hand. Some window managers lose the second click otherwise.
    fn double_click(&mut self) {
        self.desk.click(Primary);
        std::thread::sleep(Duration::from_millis(60));
        self.desk.click(Primary);
    }
    /// Moves the pointer in steps while the button is held, as a hand does.
    fn press_and_move(&mut self, from: (f64, f64), to: (f64, f64)) -> Result {
        self.desk.point_at(from.0, from.1);
        self.desk.button(Primary, true);
        self.app.catch_up()?;
        for i in 1..=10 {
            let along = i as f64 / 10.0;
            self.desk.point_at(from.0 + (to.0 - from.0) * along, from.1 + (to.1 - from.1) * along);
            std::thread::sleep(Duration::from_millis(16));
        }
        Ok(())
    }
    fn drag(&mut self, from: (f64, f64), to: (f64, f64)) -> Result {
        self.press_and_move(from, to)?;
        self.desk.button(Primary, false);
        Ok(())
    }
    /// Drags a window or its edge until `f` is true, and returns how the window is then.
    fn drag_window(&mut self, from: (f64, f64), by: (f64, f64), what: &str, f: impl Fn(&Seen) -> bool) -> Result<Seen> {
        let along = |part: f64| (from.0 + by.0 * part, from.1 + by.1 * part);
        if !cfg!(target_os = "linux") {
            self.press_and_move(from, along(1.0))?;
        } else {
            let place = |s: Seen| (s.x, s.y, s.w, s.h);
            let before = self.look(TITLE).map(place);
            self.desk.point_at(from.0, from.1);
            self.desk.button(Primary, true);
            self.app.catch_up()?;
            // Window managers count from where the pointer is when they begin, which may be late.
            // They also leave out steps while the app is slow. So the hand is never quite still,
            // and goes on once the window follows.
            let mut at = 0.1;
            until("the window to follow the pointer", || {
                at = 0.3 - at;
                self.desk.point_at(along(at).0, along(at).1);
                (self.look(TITLE).map(place) != before).then_some(())
            })?;
            let mut last = None;
            let r = until(what, || {
                at = if at < 1.0 { at + 0.1 } else { 0.98 };
                self.desk.point_at(along(at).0, along(at).1);
                last = self.look(TITLE);
                last.filter(&f)
            });
            r.map_err(|e| format!("{e}, but it is {last:?}"))?;
        }
        self.desk.button(Primary, false);
        self.settle()?;
        self.window(what, f)
    }
    /// Clicks a button and waits until the app has counted that.
    fn click_works(&mut self) -> Result {
        self.app.catch_up()?;
        let before: u32 = self.app.get("clicks").and_then(|c| c.parse().ok()).unwrap_or_default();
        self.click("button")?;
        self.app.wait("clicks", &(before + 1).to_string())
    }
    fn press(&mut self, keys: &[Key]) {
        self.desk.press(keys);
    }
    /// Moves the keyboard focus with a click. Waits for that, because window managers look at
    /// clicks before the app gets them, but not at keys.
    fn focus(&mut self, name: &str) -> Result {
        if self.app.get("focus").is_some_and(|f| f == name) {
            return Ok(());
        }
        self.click(name)?;
        self.app.wait("focus", name)
    }
    /// Empties the text field and moves the focus there.
    fn empty_field(&mut self) -> Result {
        self.app.tell("text ");
        self.app.catch_up()?;
        self.focus("field")
    }

    /// Saves a picture of the screen once everything rests.
    fn photo(&mut self, name: &str) -> Result {
        self.app.draw()?;
        // Neither the app nor the system says when animations are over.
        std::thread::sleep(Duration::from_millis(if MAC { 1200 } else { 400 }));
        self.desk.photo(name);
        Ok(())
    }

    fn opens(&mut self) -> Result {
        self.app.numbers::<4>("probe")?;
        let s = self.window("the window to become active", |s| s.active)?;
        self.app.wait("active", "true")?;
        self.app.wait("early", "true")?;
        // It is less for a moment if the desktop starts to blend windows only now.
        self.app.wait("size", "720 480")?;
        let s = self.window("the window to have its size", |n| (n.w, n.h) == (720.0 * s.scale, 480.0 * s.scale))?;
        let [scale] = self.app.numbers("scale")?;
        println!("        720 by 480, scaled by {scale}, at {}, {}", s.x, s.y);
        expect(MAC || s.scale == scale, || format!("the system scales by {}", s.scale))
    }

    fn clicks(&mut self) -> Result {
        self.click_works()?;
        self.point_at("probe", 0.5, 0.5)?;
        self.double_click();
        self.app.wait("pressed", "Primary 2")?;
        self.desk.click(Secondary);
        self.app.wait("pressed", "Secondary 1")
    }

    fn drags(&mut self) -> Result {
        let (from, to) = (self.place("slider", 0.04, 0.5)?, self.place("slider", 1.3, 3.0)?);
        self.drag(from, to)?;
        self.app.wait("level", "1")
    }

    fn wheel(&mut self) -> Result {
        let notch = |x: f64, y: f64| format!("Moved false {x} {y}");
        self.point_at("probe", 0.5, 0.5)?;
        self.app.catch_up()?;
        for (x, y) in [(0.0, -1.0), (0.0, 1.0), (1.0, 0.0), (-1.0, 0.0)] {
            let mark = self.app.mark();
            self.desk.wheel(x, y);
            let far = until("the wheel", || {
                let all = self.app.since(mark, "wheel");
                let sum =
                    |i: usize| -> f64 { all.iter().filter_map(|l| l.split(' ').nth(i)?.parse::<f64>().ok()).sum() };
                (!all.is_empty()).then(|| (sum(2), sum(3)))
            })?;
            println!("        a notch of {x}, {y} is {far:?} px");
            if !MAC {
                self.app.wait_for("wheel", "one notch", |v| v.starts_with(&notch(x * 60.0, y * 60.0)).then_some(()))?;
            }
        }
        self.point_at("list", 0.5, 0.5)?;
        // Windows may tell about the wheel first.
        self.app.wait("pointer", "list")?;
        self.desk.wheel(0.0, -1.0);
        if MAC {
            return self.app.wait_for("offset", "more than 0", |v| (!v.ends_with(" 0")).then_some(()));
        }
        self.app.wait("offset", "0 60")
    }

    fn swipes(&mut self) -> Result {
        self.point_at("rows", 0.9, 0.5)?;
        self.app.wait("pointer", "rows")?;
        if self.desk.swipe() {
            return self.app.wait("removed", "row 1");
        }
        println!("        cannot be done here");
        Ok(())
    }

    fn types(&mut self) -> Result {
        self.empty_field()?;
        self.desk.type_text("Hello, World 1!");
        self.app.wait("text", "Hello, World 1!")?;
        for (layout, text) in self.desk.layouts() {
            self.desk.set_layout(&mut self.app, layout);
            self.empty_field()?;
            self.desk.type_text(text);
            let r = self.app.wait("text", text);
            self.desk.set_layout(&mut self.app, "us");
            r.map_err(|e| format!("{layout}: {e}"))?;
        }
        Ok(())
    }

    fn shortcuts(&mut self) -> Result {
        self.focus("probe")?;
        self.press(&[COMMAND, Key::Char('k')]);
        self.app.wait("shortcut", "cmd+k")?;
        self.press(&[Key::Alt, Key::Char('j')]);
        self.app.wait("shortcut", "alt+j")?;
        self.press(&[COMMAND, Key::Shift, Key::Char('1')]);
        self.app.wait("shortcut", "cmd+shift+1")
    }

    fn clipboard(&mut self) -> Result {
        let mut board = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        self.empty_field()?;
        self.desk.type_text("copied");
        self.app.wait("text", "copied")?;
        self.press(&[COMMAND, Key::Char('a')]);
        self.press(&[COMMAND, Key::Char('c')]);
        until("the copy", || board.get_text().ok().filter(|t| t == "copied"))?;
        let other = "Grüße, 世界 🌍";
        board.set_text(other).map_err(|e| e.to_string())?;
        self.press(&[COMMAND, Key::Char('v')]);
        self.app.wait("text", other)
    }

    /// All items of the bar at the top of the screen, as the system knows them.
    fn menus(&mut self) -> Result<Vec<String>> {
        let mark = self.app.mark();
        self.app.tell("menus");
        self.app.catch_up()?;
        Ok(self.app.since(mark, "menu"))
    }
    fn menu_bar(&mut self) -> Result {
        self.focus("probe")?;
        self.app.draw()?;
        let all = self.menus()?;
        all.iter().for_each(|m| println!("        {m}"));
        let titles: Vec<_> = all.iter().filter(|m| !m.starts_with(' ')).skip(1).map(|m| m.trim()).collect();
        expect(titles == ["File", "Edit", "View", "Window"], || format!("the menus are {titles:?}"))?;
        // Edit is first of all what the kit says about it, whatever the system adds.
        for want in
            ["  Count [j]", "  Pale pale", "  Rests on", "    Inside", "  Select All [a] pale", "  Minimize [m]"]
        {
            expect(all.iter().any(|m| m == want), || format!("{want:?} is missing"))?;
        }
        expect(all.iter().any(|m| m.contains(TITLE)), || "the window is not in the list of windows".into())?;
        let quits = all.iter().filter(|m| m.contains("[q]")).count();
        expect(quits == 1, || format!("{quits} items quit"))
    }
    /// Waits until a number has the value that it should have, and a little longer, because it
    /// should not get any larger.
    fn stays_at(&mut self, name: &str, value: &str) -> Result {
        self.app.wait(name, value)?;
        std::thread::sleep(Duration::from_millis(300));
        self.app.catch_up()?;
        self.app.wait(name, value)
    }
    fn menu_shortcuts(&mut self) -> Result {
        for (place, count) in [("probe", "1"), ("field", "2")] {
            self.focus(place)?;
            self.press(&[COMMAND, Key::Char('j')]);
            self.stays_at("counted", count)?;
        }
        Ok(())
    }
    fn menu_edits(&mut self) -> Result {
        let mut board = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        self.empty_field()?;
        self.desk.type_text("from the menu");
        self.app.wait("text", "from the menu")?;
        for item in ["Select All", "Cut"] {
            self.app.draw()?;
            self.app.tell(&format!("choose {item}"));
            self.app.catch_up()?;
        }
        self.app.wait("text", "")?;
        until("the text on the clipboard", || board.get_text().ok().filter(|t| t == "from the menu"))?;
        self.app.draw()?;
        self.app.tell("choose Undo");
        self.app.wait("text", "from the menu")
    }
    /// Opens a menu with the mouse and chooses its first item with the keyboard.
    fn menu_click(&mut self) -> Result {
        // First without the mouse. If this works and the rest does not, only the test is wrong.
        self.app.tell("choose Choose, done 0 times");
        self.app.wait("chosen", "1")?;
        self.app.draw()?;
        let all = self.menus()?;
        for want in ["  Choose, done 1 times", "  Often on"] {
            expect(all.iter().any(|m| m == want), || format!("{want:?} is missing in {all:?}"))?;
        }
        let Some((x, y)) = self.desk.place_of_menu(self.app.id(), "View") else {
            println!("        the system does not say where the menu is, so the mouse is not tried");
            return Ok(());
        };
        println!("        the menu is at {x}, {y}");
        self.desk.point_at(x, y);
        self.desk.click(Primary);
        std::thread::sleep(Duration::from_millis(800));
        self.desk.photo("desktop-menu");
        self.desk.choose_first();
        self.app.wait("chosen", "2")?;
        self.app.wait("active", "true")?;
        self.click_works()
    }
    fn quits(&mut self) -> Result {
        self.app.tell("stay");
        self.app.catch_up()?;
        self.press(&[COMMAND, Key::Char('q')]);
        self.stays_at("asked", "1")?;
        self.app.tell("go");
        self.click_works()
    }

    /// Opens the dialog of the system, first to cancel it and then to use the name that it suggests.
    fn saves(&mut self) -> Result {
        if let Some(why) = self.desk.without_dialogs() {
            println!("        left out: {why}");
            return Ok(());
        }
        let folder = std::env::temp_dir().join(format!("liquid-saves-{}", std::process::id()));
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let r = self.saves_in(&folder);
        let _ = std::fs::remove_dir_all(folder);
        r
    }
    fn saves_in(&mut self, folder: &std::path::Path) -> Result {
        let file = folder.join("wish.txt").display().to_string();
        self.click_works()?;
        for chosen in [None, Some(file.as_str())] {
            self.desk.will_choose(chosen);
            self.app.tell(&format!("save {}", folder.display()));
            if cfg!(target_os = "linux") {
                let asked = until("the dialog", || self.desk.dialogs().pop())?;
                let expected = format!(
                    "save title=\"A wish\" parent=x11 several=false folders=false filters=Text *.txt *.TXT in={} \
                     name=wish.txt",
                    folder.display()
                );
                expect(asked == expected, || format!("the portal was asked to {asked}"))?;
                // It takes a moment until the app has the answer and lets another dialog open.
                std::thread::sleep(Duration::from_millis(400));
            } else {
                self.app.wait("active", "false")?;
                std::thread::sleep(Duration::from_millis(1500));
                self.desk.photo("desktop-save");
                // It may be there for a while before it listens.
                until("the dialog to close", || {
                    self.press(&[if chosen.is_some() { Key::Enter } else { Key::Escape }]);
                    std::thread::sleep(Duration::from_millis(1500));
                    self.app.get("active").filter(|a| a == "true")
                })?;
            }
            // The app goes on afterwards, also for a pointer that has not moved. On macOS, a click
            // may come too early for a window that has just lost its sheet.
            if !MAC {
                self.app.catch_up()?;
                let before: u32 = self.app.get("clicks").and_then(|c| c.parse().ok()).unwrap_or_default();
                self.desk.click(Primary);
                self.app.wait("clicks", &(before + 1).to_string())?;
            }
            self.click_works()?;
            expect(chosen.is_some() || self.app.get("saves").is_none(), || "canceling saves something".into())?;
        }
        // The system may write the folders before in another way.
        let end = |f: &str| f.rsplit(['/', '\\']).take(2).map(str::to_owned).collect::<Vec<_>>();
        self.app.wait_for("saves", &file, |v| (end(v) == end(&file)).then_some(()))
    }

    /// Only where nothing really opens.
    fn link(&mut self) -> Result {
        if let Some(why) = self.desk.without_dialogs() {
            println!("        left out: {why}");
            return Ok(());
        }
        self.app.tell("link https://example.com/a?b=c");
        let asked = until("the link", || self.desk.dialogs().pop())?;
        expect(asked == "link https://example.com/a?b=c", || format!("the portal was asked for {asked}"))
    }

    /// Brings the other window to the front, and opens it if there is none.
    fn show_other_window(&mut self) -> Result {
        self.app.tell("open");
        self.app.wait("other", "active true")?;
        self.app.wait("active", "false")
    }

    /// Control is held while another window comes to the front, and let go there.
    fn leaves_with_a_key(&mut self) -> Result {
        self.focus("probe")?;
        self.desk.key(Key::Control, true);
        self.app.wait_for("key", "Control", |v| v.contains("Control").then_some(()))?;
        self.show_other_window()?;
        self.desk.key(Key::Control, false);
        // Somewhere else than before, or macOS takes it for the rest of a double click.
        let at = self.place("probe", 0.8, 0.5)?;
        self.desk.point_at(at.0, at.1);
        self.desk.click(Primary);
        self.app.wait("other", "active false")?;
        self.app.wait("active", "true")?;
        self.press(&[Key::Char('x')]);
        let plain = |v: &str| (v.contains("Character(\"x\")") && !v.contains("true")).then_some(());
        self.app.wait_for("key", "x without Control", plain)
    }

    fn moves_window(&mut self) -> Result {
        let from = self.place("title", 0.5, 0.5)?;
        let before = self.window("the window", |_| true)?;
        let by = (80.0 * before.scale, 50.0 * before.scale);
        // The first few pixels only show that it is a drag, and the rest must not get lost.
        let near = |a: f64, b: f64| b - a < 40.0 * before.scale && a <= b;
        let there = |s: &Seen| near(s.x - before.x, by.0) && near(s.y - before.y, by.1);
        let after = self.drag_window(from, by, "the window to move", there)?;
        expect((after.w, after.h) == (before.w, before.h), || format!("its size became {after:?}"))?;
        self.click_works()
    }

    fn resizes_window(&mut self) -> Result {
        let s = self.window("the window", |_| true)?;
        // The outermost pixels are cut off where corners are round.
        let corner = (s.x + s.w - 3.0 * s.scale, s.y + s.h - 3.0 * s.scale);
        let grown = |n: &Seen| n.w > s.w + 40.0 * s.scale && n.h > s.h + 20.0 * s.scale;
        let wider = self.drag_window(corner, (60.0 * s.scale, 40.0 * s.scale), "the window to grow", grown)?;
        self.app.wait("size", &format!("{} {}", wider.w / s.scale, wider.h / s.scale))?;
        let left = (s.x + 0.5, s.y + s.h / 2.0);
        let moved = |n: &Seen| n.x > wider.x + 40.0 * s.scale && (n.x + n.w - wider.x - wider.w).abs() < 2.0;
        self.drag_window(left, (60.0 * s.scale, 0.0), "the left edge to move while the right one stays", moved)?;
        Ok(())
    }
    /// Waits until the window manager is done with a window. It keeps all input until then.
    fn settle(&mut self) -> Result {
        until("the window manager to let go of the pointer", || self.desk.is_free().then_some(()))?;
        self.app.catch_up()?;
        self.app.wait("active", "true")
    }

    fn maximises(&mut self) -> Result {
        let before = self.window("the window", |s| !s.maximized)?;
        self.point_at("title", 0.5, 0.5)?;
        self.double_click();
        let large = self.window("the window to be maximised", |s| s.maximized && s.w > before.w)?;
        self.app.wait("maximized", "true")?;
        self.app.wait("size", &format!("{} {}", large.w / large.scale, large.h / large.scale))?;
        self.photo("desktop-maximised")?;
        self.point_at("title", 0.5, 0.5)?;
        // A third click would not be a double click.
        self.desk.pause_between_clicks();
        self.double_click();
        let same = |s: &Seen| !s.maximized && (s.x, s.y, s.w, s.h) == (before.x, before.y, before.w, before.h);
        self.window(&format!("the window to be as before, {before:?}"), same)?;
        self.app.wait("maximized", "false")?;
        if MAC { Ok(()) } else { self.maximises_with_the_button(before) }
    }
    fn maximises_with_the_button(&mut self, before: Seen) -> Result {
        self.point_at("controls", 0.5, 0.5)?;
        // Windows 11 offers layouts by now.
        self.desk.pause_between_clicks();
        self.desk.photo("desktop-layouts");
        self.desk.click(Primary);
        self.window("the button to maximise the window", |s| s.maximized && s.w > before.w)?;
        self.app.wait("maximized", "true")?;
        self.point_at("controls", 0.5, 0.5)?;
        self.app.catch_up()?;
        self.desk.click(Primary);
        self.window("the button to restore the window", |s| !s.maximized && s.w == before.w)?;
        self.app.wait("maximized", "false")
    }

    fn window_menu(&mut self) -> Result {
        if !self.desk.has_menus() {
            println!("        there is none here");
            return Ok(());
        }
        self.point_at("title", 0.5, 0.5)?;
        self.app.catch_up()?;
        self.desk.click(Secondary);
        let app = self.app.id();
        until("the menu", || self.desk.has_menu(app).then_some(()))?;
        self.press(&[Key::Escape]);
        until("the menu to close", || (!self.desk.has_menu(app)).then_some(()))?;
        self.desk.pause_between_clicks();
        self.click_works()
    }

    fn minimises(&mut self) -> Result {
        self.app.tell("move");
        let frames = |t: &Test| t.app.get("frames").and_then(|f| f.parse::<u32>().ok()).unwrap_or_default();
        let before = frames(self);
        until("it to move", || (frames(self) > before + 5).then_some(()))?;
        if MAC {
            self.press(&[Key::Meta, Key::Char('m')]);
        } else {
            self.point_at("controls", 1.0 / 6.0, 0.5)?;
            self.desk.click(Primary);
        }
        self.window("the window to be minimised", |s| s.minimized)?;
        let mut last = frames(self);
        until("it to stop drawing", || {
            std::thread::sleep(Duration::from_millis(500));
            let now = frames(self);
            (std::mem::replace(&mut last, now) == now).then_some(())
        })?;
        self.app.catch_up()?;
        self.desk.restore(&mut self.app);
        self.window("the window to come back", |s| !s.minimized)?;
        until("it to draw again", || (frames(self) > last + 5).then_some(()))?;
        self.app.tell("rest");
        self.click_works()
    }

    fn hurry(&mut self) -> Result {
        self.point_at("button", 0.5, 0.5)?;
        self.app.tell("hurry");
        std::thread::sleep(Duration::from_millis(300));
        let start = Instant::now();
        let before = self.app.get("clicks");
        self.desk.click(Primary);
        until("a click to arrive", || (self.app.get("clicks") != before).then_some(()))?;
        println!("        a click took {} ms", start.elapsed().as_millis());
        expect(self.app.get("calm").is_none(), || "it only arrived when the updates ended".into())?;
        self.app.wait("calm", "true")
    }

    fn full_screen(&mut self) -> Result {
        let before = self.window("the window", |s| !s.fullscreen)?;
        if MAC {
            self.press(&[Key::Control, Key::Meta, Key::Char('f')]);
        } else {
            self.app.tell("full screen");
        }
        let (w, h) = self.desk.screen();
        self.window("the window to fill the screen", |s| s.fullscreen && (s.w, s.h) == (w, h))?;
        self.app.wait("size", &format!("{} {}", w / before.scale, h / before.scale))?;
        self.photo("desktop-full-screen")?;
        // macOS does not listen while it is still moving things, which takes one or two seconds.
        let mut asked = None::<Instant>;
        until("the window to leave the full screen", || {
            if asked.is_none_or(|a| a.elapsed() > Duration::from_secs(4)) {
                self.app.tell("full screen");
                asked = Some(Instant::now());
            }
            self.look(TITLE).filter(|s| !s.fullscreen)
        })?;
        let same = |s: &Seen| !s.fullscreen && (s.x, s.y, s.w, s.h) == (before.x, before.y, before.w, before.h);
        self.window(&format!("the window to be as before, {before:?}"), same)?;
        let start = Instant::now();
        self.app.wait("size", &format!("{} {}", before.w / before.scale, before.h / before.scale))?;
        println!("        drawn as before after {} ms", start.elapsed().as_millis());
        self.photo("desktop-after-full-screen")
    }

    fn dark(&mut self) -> Result {
        let before = self.app.get("dark").unwrap_or_default() == "true";
        if !self.desk.set_dark(!before) {
            println!("        cannot be changed here");
            return Ok(());
        }
        let r = self.app.wait("dark", &(!before).to_string());
        self.photo("desktop-dark")?;
        self.desk.set_dark(before);
        r.and_then(|_| self.app.wait("dark", &before.to_string()))
    }

    fn second_window(&mut self) -> Result {
        self.show_other_window()?;
        until("the other window", || self.look(OTHER).filter(|s| s.active))?;
        self.photo("desktop-two-windows")?;
        if MAC {
            // Whether the keys arrive is one thing, and what comes of them another.
            self.desk.key(Key::Meta, true);
            self.app.wait_for("heard", "Command", |k| k.contains("Super").then_some(()))?;
            self.press(&[Key::Char('w')]);
            self.desk.key(Key::Meta, false);
            self.app.wait_for("heard", "W", |k| k.contains("\"w\"").then_some(()))?;
        } else {
            self.press(&[Key::Alt, Key::F4]);
        }
        until("the other window to close", || self.look(OTHER).is_none().then_some(()))?;
        self.app.wait("active", "true")
    }

    fn comes_back(&mut self, places: &std::path::Path) -> Result {
        let before = self.window("the window", |_| true)?;
        self.focus("field")?;
        self.app.wait("editing", "true")?;
        if MAC {
            self.press(&[Key::Meta, Key::Char('w')]);
        } else {
            self.point_at("controls", 5.0 / 6.0, 0.5)?;
            self.desk.click(Primary);
        }
        expect(self.app.wait_for_end()?, || "it ended with an error".into())?;
        self.app.wait("quit", "true")?;
        self.app.wait("editing", "false")?;
        self.app = Running::start(places);
        let same = |s: &Seen| (s.x, s.y, s.w, s.h) == (before.x, before.y, before.w, before.h);
        self.window(&format!("the window to be as before, {before:?}"), same)?;
        self.app.wait("active", "true")
    }

    /// Updates go on while the window that they were sent from goes away.
    fn loses_the_main_window(&mut self) -> Result {
        self.show_other_window()?;
        until("the other window", || self.look(OTHER))?;
        self.app.tell("hurry");
        self.app.tell("close");
        until("the main window to close", || self.look(TITLE).is_none().then_some(()))?;
        expect(self.app.get("calm").is_none(), || "it only closed when the updates ended".into())?;
        self.app.wait("calm", "true")?;
        self.app.tell("echo still there");
        self.app.wait("echo", "still there")
    }
}

/// Where a picture of this name belongs: with those of the other tests.
pub fn picture(name: &str) -> std::path::PathBuf {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out");
    let _ = std::fs::create_dir_all(&folder);
    folder.join(name).with_extension("png")
}
