//! The desktop on macOS: input through events of Quartz. The app itself tells about its
//! windows, because other processes may not know much about them.

use std::process::Command;
use std::time::{Duration, Instant};

use liquid_rust::PointerButton;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSApplication, NSControlStateValueOn, NSMenu, NSScreen, NSWindow, NSWindowStyleMask};
use objc2_core_foundation::CGPoint;
use objc2_core_graphics::{
    CGDisplayBounds, CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventType, CGMainDisplayID,
    CGMouseButton, CGPreflightPostEventAccess, CGScrollEventUnit,
};
use objc2_foundation::NSString;

use crate::running::{Key, Running, Seen};

pub struct Desktop {
    held: Vec<Key>,
    /// Whether the main button is down.
    pressed: bool,
    at: CGPoint,
    /// When and where a button went down last, and how often in a row.
    clicked: Option<(Instant, CGPoint, i64)>,
}

/// What is typed with Option and then a letter, and with Option alone.
const DEAD: [(char, char, char); 2] = [('é', 'e', 'e'), ('ñ', 'n', 'n')];
const OPTION: [(char, char, bool); 2] = [('ß', 's', false), ('€', '2', true)];
/// The keys of an American keyboard, in the order of their numbers.
const KEYS: &str = "asdfhgzxcv\0bqweryt123465=97-80]ou[ip\0lj'k;\\,/nm.\0 `";
const SHIFTED: &str = "ASDFHGZXCV\0BQWERYT!@#$^%+(&_*)}OU{IP\0LJ\"K:|<?NM>\0\0~";

impl Desktop {
    pub fn open() -> Self {
        if !CGPreflightPostEventAccess() {
            println!("macOS does not let this program operate others, so little will work");
        }
        Desktop { held: Vec::new(), pressed: false, at: CGPoint::new(0.0, 0.0), clicked: None }
    }

    // ---- input ---------------------------------------------------------------

    fn mouse(&self, kind: CGEventType, button: CGMouseButton) {
        let e = CGEvent::new_mouse_event(None, kind, self.at, button);
        let clicks = self.clicked.map_or(1, |c| c.2);
        CGEvent::set_integer_value_field(e.as_deref(), CGEventField::MouseEventClickState, clicks);
        CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
    }
    pub fn point_at(&mut self, x: f64, y: f64) {
        self.at = CGPoint::new(x, y);
        self.mouse(
            if self.pressed { CGEventType::LeftMouseDragged } else { CGEventType::MouseMoved },
            CGMouseButton::Left,
        );
    }
    pub fn button(&mut self, b: PointerButton, down: bool) {
        let button = if b == PointerButton::Primary { CGMouseButton::Left } else { CGMouseButton::Right };
        self.pressed = down && b == PointerButton::Primary;
        if down {
            let again = self.clicked.filter(|c| c.0.elapsed() < Duration::from_millis(400) && c.1 == self.at);
            self.clicked = Some((Instant::now(), self.at, again.map_or(1, |c| c.2 + 1)));
        }
        self.mouse(
            match (b, down) {
                (PointerButton::Primary, true) => CGEventType::LeftMouseDown,
                (PointerButton::Primary, false) => CGEventType::LeftMouseUp,
                (_, true) => CGEventType::RightMouseDown,
                (_, false) => CGEventType::RightMouseUp,
            },
            button,
        );
    }
    pub fn click(&mut self, b: PointerButton) {
        self.button(b, true);
        self.button(b, false);
    }
    /// Whether nothing but the app gets the input.
    pub fn is_free(&self) -> bool {
        true
    }
    /// Longer than the pause within a double click.
    pub fn pause_between_clicks(&self) {
        std::thread::sleep(Duration::from_millis(600));
    }
    /// Turns the wheel. Positive notches show what is above or to the left.
    pub fn wheel(&mut self, x: f64, y: f64) {
        let e = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Line, 2, y as i32, x as i32, 0);
        // It would be where the pointer was before the events that are still on their way.
        CGEvent::set_location(e.as_deref(), self.at);
        CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
    }
    /// Moves two fingers on a trackpad to the left, by 150 pixels in all. Returns whether that
    /// is possible.
    pub fn swipe(&mut self) -> bool {
        let (began, changed, ended) = (1, 2, 4);
        let steps = [(began, -15)].into_iter().chain([(changed, -15); 9]).chain([(ended, 0)]);
        for (phase, by) in steps {
            let e = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 2, 0, by, 0);
            CGEvent::set_location(e.as_deref(), self.at);
            CGEvent::set_integer_value_field(e.as_deref(), CGEventField::ScrollWheelEventIsContinuous, 1);
            CGEvent::set_integer_value_field(e.as_deref(), CGEventField::ScrollWheelEventScrollPhase, phase);
            CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
            std::thread::sleep(Duration::from_millis(16));
        }
        true
    }

    fn code(&self, code: u16, down: bool) {
        let e = CGEvent::new_keyboard_event(None, code, down);
        let held = |k: Key, flag: CGEventFlags| if self.held.contains(&k) { flag } else { CGEventFlags::empty() };
        let flags = held(Key::Shift, CGEventFlags::MaskShift)
            | held(Key::Control, CGEventFlags::MaskControl)
            | held(Key::Alt, CGEventFlags::MaskAlternate)
            | held(Key::AltGr, CGEventFlags::MaskAlternate)
            | held(Key::Meta, CGEventFlags::MaskCommand);
        CGEvent::set_flags(e.as_deref(), flags);
        CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
        // Events that come all at once are dropped now and then.
        std::thread::sleep(Duration::from_millis(5));
    }
    /// The number of the key for a character, and whether it needs Shift.
    fn find_key(c: char) -> Option<(u16, bool)> {
        let at = |keys: &str| keys.chars().position(|k| k == c && k != '\0').map(|i| i as u16);
        at(KEYS).map(|i| (i, false)).or_else(|| Some((at(SHIFTED)?, true)))
    }
    pub fn key(&mut self, k: Key, down: bool) {
        let code = match k {
            Key::Char(c) => Self::find_key(c).unwrap_or_else(|| panic!("no key for {c}")).0,
            Key::Shift => 56,
            Key::Control => 59,
            Key::Alt => 58,
            // Option on the right does the same as the one on the left.
            Key::AltGr => 61,
            Key::Meta => 55,
            Key::Escape => 53,
            Key::Enter => 36,
            Key::F4 => 118,
        };
        self.held.retain(|h| *h != k);
        if down {
            self.held.push(k);
        }
        self.code(code, down);
    }
    /// Presses keys together.
    pub fn press(&mut self, keys: &[Key]) {
        for k in keys {
            self.key(*k, true);
        }
        for k in keys.iter().rev() {
            self.key(*k, false);
        }
    }
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            if let Some((_, accent, letter)) = DEAD.iter().find(|d| d.0 == c) {
                self.press(&[Key::AltGr, Key::Char(*accent)]);
                self.press(&[Key::Char(*letter)]);
            } else if let Some((_, key, shift)) = OPTION.iter().find(|d| d.0 == c) {
                let all = [Key::Shift, Key::AltGr, Key::Char(*key)];
                self.press(if *shift { &all } else { &all[1..] });
            } else {
                let (code, shift) = Self::find_key(c).unwrap_or_else(|| panic!("no key for {c}"));
                if shift {
                    self.key(Key::Shift, true);
                }
                self.code(code, true);
                self.code(code, false);
                if shift {
                    self.key(Key::Shift, false);
                }
            }
        }
    }
    pub fn release_all(&mut self) {
        self.button(PointerButton::Primary, false);
        for k in std::mem::take(&mut self.held) {
            self.key(k, false);
        }
    }

    /// Layouts to try, and what to type with them.
    pub fn layouts(&self) -> Vec<(&'static str, &'static str)> {
        vec![("us", "Olé, mañana ß 5€")]
    }
    pub fn set_layout(&mut self, _: &mut Running, _: &str) {}

    // ---- windows -------------------------------------------------------------

    pub fn look(&mut self, app: &mut Running, title: &str) -> Option<Seen> {
        let mark = app.mark();
        app.tell("look");
        app.catch_up().ok()?;
        app.since(mark, "window").iter().find_map(|l| {
            let parts: Vec<&str> = l.splitn(9, ' ').collect();
            let n: Vec<f64> = parts.iter().map_while(|p| p.parse().ok()).collect();
            let [x, y, w, h, active, minimized, maximized, fullscreen] = n[..] else { return None };
            let [active, minimized, maximized, fullscreen] =
                [active, minimized, maximized, fullscreen].map(|n| n == 1.0);
            (parts[8] == title).then_some(Seen { x, y, w, h, scale: 1.0, active, minimized, maximized, fullscreen })
        })
    }
    pub fn restore(&mut self, app: &mut Running) {
        app.tell("restore");
    }
    pub fn has_menus(&self) -> bool {
        false
    }
    pub fn has_menu(&self, _app: u32) -> bool {
        false
    }
    /// Where a menu in the bar of the app with this process number is, if this program may ask.
    pub fn place_of_menu(&self, app: u32, title: &str) -> Option<(f64, f64)> {
        let script = format!(
            "tell app \"System Events\" to get {{position, size}} of menu bar item \"{title}\" of menu bar 1 \
             of (first process whose unix id is {app})"
        );
        let r = Command::new("osascript").args(["-e", &script]).output().ok()?;
        let (said, wrong) = (String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
        println!("        the menu {title}: {} {}", said.trim(), wrong.trim());
        let n: Vec<f64> = said.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        let [x, y, w, h] = n[..] else { return None };
        Some((x + w / 2.0, y + h / 2.0))
    }
    /// What the user will do with a dialog for files. Here, they do it with the keyboard.
    pub fn will_choose(&mut self, _file: Option<&str>) {}
    /// Why dialogs for files cannot be tried.
    pub fn without_dialogs(&self) -> Option<&str> {
        None
    }
    /// What a dialog has been asked for, where the system says so.
    pub fn dialogs(&self) -> Vec<String> {
        Vec::new()
    }
    /// Chooses the first item of the menu that is open.
    pub fn choose_first(&mut self) {
        let (down, enter) = (125, 36);
        for key in [down, enter] {
            self.code(key, true);
            self.code(key, false);
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    pub fn screen(&self) -> (f64, f64) {
        let b = CGDisplayBounds(CGMainDisplayID());
        (b.size.width, b.size.height)
    }
    /// Changes what all apps should look like. Returns whether that is possible.
    pub fn set_dark(&mut self, on: bool) -> bool {
        let script = format!("tell app \"System Events\" to tell appearance preferences to set dark mode to {on}");
        Command::new("osascript").args(["-e", &script]).status().is_ok_and(|s| s.success())
    }
    /// Saves a picture of the screen.
    pub fn photo(&self, name: &str) {
        let file = crate::steps::picture(name);
        if !Command::new("screencapture").arg("-x").arg(file).status().is_ok_and(|s| s.success()) {
            println!("        no picture");
        }
    }
}

// ---- in the process of the app -----------------------------------------------

fn windows() -> Vec<Retained<NSWindow>> {
    let main = MainThreadMarker::new().expect("the app does this on its main thread");
    NSApplication::sharedApplication(main).windows().to_vec()
}

/// Says where the windows are, counted from the top left of the screen, and how they are.
pub fn tell_windows() {
    let main = MainThreadMarker::new().expect("the app does this on its main thread");
    let height = NSScreen::screens(main).to_vec().first().map_or(0.0, |s| s.frame().size.height);
    for w in windows() {
        let Some(view) = w.contentView().filter(|_| w.isVisible() || w.isMiniaturized()) else { continue };
        let r = w.convertRectToScreen(view.convertRect_toView(view.bounds(), None));
        // The style already changes when the animation begins with which a window leaves the full
        // screen. Until it ends macOS drops keys, and windows that open are lost. The main window
        // has a toolbar, which makes its title bar tall, whenever none of this is going on.
        let changes = w.title().to_string() == crate::app::TITLE && w.toolbar().is_none();
        let full = changes || w.styleMask().contains(NSWindowStyleMask::FullScreen);
        let is = [w.isKeyWindow(), w.isMiniaturized(), w.isZoomed() && !full, full];
        let [a, b, c, d] = is.map(|b| b as u8);
        let top = height - r.origin.y - r.size.height;
        println!("window {} {top} {} {} {a} {b} {c} {d} {}", r.origin.x, r.size.width, r.size.height, w.title());
    }
}
pub fn restore_window() {
    for w in windows().iter().filter(|w| w.isMiniaturized()) {
        w.deminiaturize(None);
    }
}

fn main_menu() -> Retained<NSMenu> {
    let main = MainThreadMarker::new().expect("the app does this on its main thread");
    NSApplication::sharedApplication(main).mainMenu().expect("the app has menus")
}
/// Says what is in the bar at the top of the screen, with what the system has added.
pub fn tell_menus() {
    fn tell(menu: &NSMenu, depth: usize) {
        // Otherwise only opening it finds out which items are pale.
        menu.update();
        for i in menu.itemArray() {
            let keys = i.keyEquivalent().to_string();
            let keys = if keys.is_empty() { keys } else { format!(" [{keys}]") };
            let on = if i.state() == NSControlStateValueOn { " on" } else { "" };
            let pale = if i.isEnabled() || i.isSeparatorItem() { "" } else { " pale" };
            let title = if i.isSeparatorItem() { "-".into() } else { i.title().to_string() };
            println!("menu {}{title}{keys}{on}{pale}", "  ".repeat(depth));
            if let Some(m) = i.submenu() {
                tell(&m, depth + 1);
            }
        }
    }
    tell(&main_menu(), 0);
}
/// Does what choosing an item does.
pub fn choose(title: &str) {
    fn find(menu: &NSMenu, title: &str) -> Option<(Retained<NSMenu>, isize)> {
        let at = menu.indexOfItemWithTitle(&NSString::from_str(title));
        if at >= 0 {
            return Some((menu.retain(), at));
        }
        menu.itemArray().iter().find_map(|i| find(&*i.submenu()?, title))
    }
    let Some((menu, at)) = find(&main_menu(), title) else { return println!("no item is called {title}") };
    menu.update();
    menu.performActionForItemAtIndex(at);
}
