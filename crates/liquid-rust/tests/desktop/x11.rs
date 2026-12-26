//! The desktop on X11: input through the XTEST extension, and windows as their manager
//! describes them.

use std::process::Command;
use std::time::Duration;

use liquid_rust::PointerButton;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ClientMessageEvent, ConnectionExt as _, EventMask,
    GrabMode, GrabStatus, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT, MapState, Window,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use crate::portal::Portal;
use crate::running::{Key, Running, Seen, until};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _GTK_FRAME_EXTENTS,
        _GTK_SHOW_WINDOW_MENU,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_SUPPORTED,
        _NET_SUPPORTING_WM_CHECK,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_MAXIMIZED_VERT,
    }
}

pub struct Desktop {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    held: Vec<Key>,
    portal: Option<Portal>,
}

/// Accents that are typed before the letter.
const DEAD: [(char, u32, char); 2] = [('é', 0xfe51, 'e'), ('ñ', 0xfe53, 'n')];

impl Desktop {
    pub fn open() -> Self {
        let (conn, screen) = x11rb::connect(None).expect("an X server");
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        conn.xtest_get_version(2, 2).unwrap().reply().expect("the XTEST extension");
        let desk = Desktop { conn, root, atoms, held: Vec::new(), portal: Portal::open() };
        let manager = || desk.property(root, desk.atoms._NET_SUPPORTING_WM_CHECK).first().copied();
        until("a window manager", manager).unwrap();
        desk
    }

    // ---- input ---------------------------------------------------------------

    fn input(&self, kind: u8, detail: u8, x: i16, y: i16) {
        self.conn.xtest_fake_input(kind, detail, 0, self.root, x, y, 0).unwrap().check().unwrap();
    }
    pub fn point_at(&mut self, x: f64, y: f64) {
        self.input(MOTION_NOTIFY_EVENT, 0, x.round() as i16, y.round() as i16);
    }
    fn button_number(&mut self, number: u8, down: bool) {
        self.input(if down { BUTTON_PRESS_EVENT } else { BUTTON_RELEASE_EVENT }, number, 0, 0);
    }
    pub fn button(&mut self, b: PointerButton, down: bool) {
        self.button_number(if b == PointerButton::Primary { 1 } else { 3 }, down);
    }
    pub fn click(&mut self, b: PointerButton) {
        self.button(b, true);
        self.button(b, false);
    }
    /// Whether the window manager takes no input for itself, as it does while it moves a window
    /// and a little longer.
    pub fn is_free(&self) -> bool {
        // Nobody can have the pointer while somebody else does. In the window where it is
        // already, this goes unnoticed.
        let window = self.find(crate::app::TITLE).unwrap_or(self.root);
        let ask = self.conn.grab_pointer(
            true,
            window,
            EventMask::NO_EVENT,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        );
        let free = ask.unwrap().reply().is_ok_and(|r| r.status == GrabStatus::SUCCESS);
        if free {
            self.conn.ungrab_pointer(x11rb::CURRENT_TIME).unwrap().check().unwrap();
        }
        free
    }
    /// Longer than the pause within a double click.
    pub fn pause_between_clicks(&self) {
        std::thread::sleep(Duration::from_millis(500));
    }
    /// Turns the wheel by whole notches. Positive ones show what is above or to the left.
    pub fn wheel(&mut self, x: f64, y: f64) {
        for (by, less, more) in [(x, 7, 6), (y, 5, 4)] {
            for _ in 0..by.abs() as u32 {
                let number = if by < 0.0 { less } else { more };
                self.button_number(number, true);
                self.button_number(number, false);
            }
        }
    }
    /// Would move two fingers on a trackpad, but XTEST has none.
    pub fn swipe(&mut self) -> bool {
        false
    }

    /// The key that gives `keysym`, and which of the levels that needs.
    fn find_key(&self, keysym: u32) -> Option<(u8, usize)> {
        let (first, last) = (self.conn.setup().min_keycode, self.conn.setup().max_keycode);
        let map = self.conn.get_keyboard_mapping(first, last - first + 1).unwrap().reply().unwrap();
        let per_key = map.keysyms_per_keycode as usize;
        // Plain, with Shift, with AltGr and with both. In between is a second layout.
        [0, 1, 4, 5].into_iter().find_map(|level| {
            let i = map.keysyms.chunks(per_key).position(|k| k.get(level) == Some(&keysym))?;
            Some((first + i as u8, level))
        })
    }
    pub fn key(&mut self, k: Key, down: bool) {
        let keysym = match k {
            Key::Char(c) => keysym(c),
            Key::Shift => 0xffe1,
            Key::Control => 0xffe3,
            Key::Alt => 0xffe9,
            Key::AltGr => 0xfe03,
            Key::Meta => 0xffeb,
            Key::Escape => 0xff1b,
            Key::Enter => 0xff0d,
            Key::F4 => 0xffc1,
        };
        let (code, _) = self.find_key(keysym).unwrap_or_else(|| panic!("no key for {k:?}"));
        self.input(if down { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT }, code, 0, 0);
        self.held.retain(|h| *h != k);
        if down {
            self.held.push(k);
        }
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
            match self.find_key(keysym(c)) {
                Some(key) => self.tap(key),
                None => {
                    let (_, accent, letter) =
                        *DEAD.iter().find(|d| d.0 == c).unwrap_or_else(|| panic!("no key for {c}"));
                    self.tap(self.find_key(accent).expect("the layout has dead keys"));
                    self.type_text(&letter.to_string());
                }
            }
        }
    }
    fn tap(&mut self, (code, level): (u8, usize)) {
        let with = [(level % 2 == 1, Key::Shift), (level > 1, Key::AltGr)];
        let with: Vec<Key> = with.into_iter().filter(|w| w.0).map(|w| w.1).collect();
        for k in &with {
            self.key(*k, true);
        }
        self.input(KEY_PRESS_EVENT, code, 0, 0);
        self.input(KEY_RELEASE_EVENT, code, 0, 0);
        for k in with.iter().rev() {
            self.key(*k, false);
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
        vec![("de", "Grüße @ 5€"), ("us(intl)", "Olé, mañana"), ("ru", "Привет")]
    }
    pub fn set_layout(&mut self, _: &mut Running, name: &str) {
        let done = Command::new("setxkbmap").arg(name).status().is_ok_and(|s| s.success());
        assert!(done, "setxkbmap {name}");
    }

    // ---- windows -------------------------------------------------------------

    fn property(&self, w: Window, property: Atom) -> Vec<u32> {
        let r = self.conn.get_property(false, w, property, AtomEnum::ANY, 0, 1024).unwrap().reply();
        r.ok().and_then(|r| Some(r.value32()?.collect())).unwrap_or_default()
    }
    fn find(&self, title: &str) -> Option<Window> {
        let all = self.property(self.root, self.atoms._NET_CLIENT_LIST);
        all.into_iter().find(|w| {
            let name = self.conn.get_property(false, *w, self.atoms._NET_WM_NAME, AtomEnum::ANY, 0, 1024);
            name.unwrap().reply().is_ok_and(|n| n.value == title.as_bytes())
        })
    }
    pub fn look(&mut self, _: &mut Running, title: &str) -> Option<Seen> {
        let w = self.find(title)?;
        let size = self.conn.get_geometry(w).unwrap().reply().ok()?;
        let at = self.conn.translate_coordinates(w, self.root, 0, 0).unwrap().reply().ok()?;
        // Left, right, top and bottom of the shadow, which is a part of the window here.
        let shadow = self.property(w, self.atoms._GTK_FRAME_EXTENTS);
        let shadow = |i: usize| shadow.get(i).copied().unwrap_or_default() as f64;
        let state = self.property(w, self.atoms._NET_WM_STATE);
        let is = |a: Atom| state.contains(&a);
        Some(Seen {
            x: at.dst_x as f64 + shadow(0),
            y: at.dst_y as f64 + shadow(2),
            w: size.width as f64 - shadow(0) - shadow(1),
            h: size.height as f64 - shadow(2) - shadow(3),
            scale: std::env::var("WINIT_X11_SCALE_FACTOR").map_or(1.0, |s| s.parse().unwrap()),
            active: self.property(self.root, self.atoms._NET_ACTIVE_WINDOW).first() == Some(&w),
            minimized: is(self.atoms._NET_WM_STATE_HIDDEN),
            maximized: is(self.atoms._NET_WM_STATE_MAXIMIZED_VERT),
            fullscreen: is(self.atoms._NET_WM_STATE_FULLSCREEN),
        })
    }
    /// Brings the main window back after it was minimised.
    pub fn restore(&mut self, _: &mut Running) {
        let w = self.find(crate::app::TITLE).expect("the window is still there");
        // As a taskbar does it.
        let e = ClientMessageEvent::new(32, w, self.atoms._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
        let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.conn.send_event(false, self.root, to, e).unwrap().check().unwrap();
    }
    /// Whether windows have menus of the system.
    /// Only macOS has a bar with the menus of apps.
    pub fn place_of_menu(&self, _app: u32, _title: &str) -> Option<(f64, f64)> {
        None
    }
    pub fn choose_first(&mut self) {}
    /// What the user will do with a dialog for files, which the portal of this test answers.
    pub fn will_choose(&mut self, file: Option<&str>) {
        if let Some(p) = &self.portal {
            p.will_choose(file);
        }
    }
    /// Why dialogs for files cannot be tried.
    pub fn without_dialogs(&self) -> Option<&str> {
        self.portal.is_none().then_some("there is no D-Bus session, or it has a portal of its own")
    }
    /// What a dialog has been asked for, where the system says so.
    pub fn dialogs(&self) -> Vec<String> {
        self.portal.as_ref().map(|p| p.asked()).unwrap_or_default()
    }
    pub fn has_menus(&self) -> bool {
        self.property(self.root, self.atoms._NET_SUPPORTED).contains(&self.atoms._GTK_SHOW_WINDOW_MENU)
    }
    /// Menus are windows that their manager does not manage.
    pub fn has_menu(&self, _app: u32) -> bool {
        let all = self.conn.query_tree(self.root).unwrap().reply().unwrap().children;
        all.into_iter().any(|w| {
            let look = || {
                Some((
                    self.conn.get_window_attributes(w).ok()?.reply().ok()?,
                    self.conn.get_geometry(w).ok()?.reply().ok()?,
                ))
            };
            look().is_some_and(|(a, g)| {
                a.override_redirect
                    && a.map_state == MapState::VIEWABLE
                    && (60..600).contains(&g.width)
                    && g.height > 60
            })
        })
    }
    pub fn screen(&self) -> (f64, f64) {
        let g = self.conn.get_geometry(self.root).unwrap().reply().unwrap();
        (g.width as f64, g.height as f64)
    }
    /// Changes what all apps should look like. Returns whether that is possible.
    pub fn set_dark(&mut self, _on: bool) -> bool {
        false
    }
    /// Saves a picture of the screen.
    pub fn photo(&self, name: &str) {
        let file = crate::steps::picture(name);
        if !Command::new("import").args(["-window", "root"]).arg(file).status().is_ok_and(|s| s.success()) {
            println!("        no picture, since ImageMagick is missing");
        }
    }
}

fn keysym(c: char) -> u32 {
    match c {
        '€' => 0x20ac,
        // Cyrillic has numbers of its own, in the order of an old encoding.
        'П' => 0x6f0,
        'р' => 0x6d2,
        'и' => 0x6c9,
        'в' => 0x6d7,
        'е' => 0x6c5,
        'т' => 0x6d4,
        c => c as u32,
    }
}
