//! The desktop on Windows: input through `SendInput`.

use std::ptr::{null, null_mut};
use std::time::Duration;

use liquid_rust::PointerButton;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RegSetKeyValueW};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::running::{Key, Running, Seen, until};

pub struct Desktop {
    held: Vec<Key>,
    layout: (HKL, &'static str),
}

/// Accents that are typed before the letter, with the American layout for other languages.
const DEAD: [(char, char, char); 2] = [('é', '\'', 'e'), ('ñ', '~', 'n')];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn find(title: &str) -> Option<HWND> {
    // SAFETY: both strings end with a zero, and outlive the call.
    let w = unsafe { FindWindowW(null(), wide(title).as_ptr()) };
    (!w.is_null()).then_some(w)
}

impl Desktop {
    pub fn open() -> Self {
        // SAFETY: nothing here has asked for sizes yet. Loading a layout has no conditions.
        let layout = unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            LoadKeyboardLayoutW(w!("00000409"), 0)
        };
        Desktop { held: Vec::new(), layout: (layout, "us") }
    }

    // ---- input ---------------------------------------------------------------

    fn send(&self, i: INPUT) {
        // SAFETY: `i` is one valid input of the size given.
        let sent = unsafe { SendInput(1, &i, size_of::<INPUT>() as i32) };
        assert_eq!(sent, 1, "Windows takes no input: {}", std::io::Error::last_os_error());
    }
    fn mouse(&self, (dx, dy): (i32, i32), data: i32, flags: MOUSE_EVENT_FLAGS) {
        let mi = MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 };
        self.send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
    }
    pub fn point_at(&mut self, x: f64, y: f64) {
        // In 65536ths of the screen, rounded so that Windows arrives at the same pixel.
        let (w, h) = self.screen();
        let part = |v: f64, all: f64| (v.round() * 65536.0 / all).ceil() as i32;
        self.mouse((part(x, w), part(y, h)), 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE);
    }
    pub fn button(&mut self, b: PointerButton, down: bool) {
        self.mouse(
            (0, 0),
            0,
            match (b, down) {
                (PointerButton::Primary, true) => MOUSEEVENTF_LEFTDOWN,
                (PointerButton::Primary, false) => MOUSEEVENTF_LEFTUP,
                (_, true) => MOUSEEVENTF_RIGHTDOWN,
                (_, false) => MOUSEEVENTF_RIGHTUP,
            },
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
        if x != 0.0 {
            self.mouse((0, 0), (-x * 120.0) as i32, MOUSEEVENTF_HWHEEL);
        }
        if y != 0.0 {
            self.mouse((0, 0), (y * 120.0) as i32, MOUSEEVENTF_WHEEL);
        }
    }
    /// Moves two fingers on a trackpad to the left, by 150 pixels in all. Returns whether that
    /// is possible.
    pub fn swipe(&mut self) -> bool {
        // They send small parts of a notch.
        for _ in 0..10 {
            self.wheel(-0.25, 0.0);
            std::thread::sleep(Duration::from_millis(16));
        }
        true
    }

    fn virtual_key(&self, key: VIRTUAL_KEY, down: bool) {
        // SAFETY: the layout was loaded and never unloaded.
        let scan = unsafe { MapVirtualKeyExW(key as u32, MAPVK_VK_TO_VSC_EX, self.layout.0) };
        let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
        if scan & 0xff00 != 0 {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        let ki = KEYBDINPUT { wVk: key, wScan: scan as u16 & 0xff, dwFlags: flags, time: 0, dwExtraInfo: 0 };
        self.send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
    }
    /// The key for a character, and whether it needs Shift, Control and Alt.
    fn find_key(&self, c: char) -> Option<(VIRTUAL_KEY, [bool; 3])> {
        // SAFETY: as above.
        let found = unsafe { VkKeyScanExW(c as u16, self.layout.0) };
        (found != -1).then(|| ((found & 0xff) as u16, [1, 2, 4].map(|bit| (found >> 8) & bit != 0)))
    }
    pub fn key(&mut self, k: Key, down: bool) {
        let key = match k {
            Key::Char(c) => self.find_key(c).unwrap_or_else(|| panic!("no key for {c}")).0,
            Key::Shift => VK_LSHIFT,
            Key::Control => VK_LCONTROL,
            Key::Alt => VK_LMENU,
            Key::AltGr => VK_RMENU,
            Key::Meta => VK_LWIN,
            Key::Escape => VK_ESCAPE,
            Key::Enter => VK_RETURN,
            Key::F4 => VK_F4,
        };
        self.virtual_key(key, down);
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
            let accent = DEAD.iter().find(|d| d.0 == c && self.layout.1 == "us(intl)");
            match (accent, self.find_key(c)) {
                (Some((_, accent, letter)), _) => {
                    self.tap(self.find_key(*accent).expect("it is on the layout"));
                    self.type_text(&letter.to_string());
                }
                (None, Some(key)) => self.tap(key),
                (None, None) => self.insert(c),
            }
        }
    }
    /// Types a character that no key has, as the emoji panel and programs that expand
    /// abbreviations do: one half at a time.
    fn insert(&self, c: char) {
        for half in c.encode_utf16(&mut [0; 2]) {
            for up in [0, KEYEVENTF_KEYUP] {
                let flags = KEYEVENTF_UNICODE | up;
                let ki = KEYBDINPUT { wVk: 0, wScan: *half, dwFlags: flags, time: 0, dwExtraInfo: 0 };
                self.send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
            }
        }
    }
    fn tap(&mut self, (key, [shift, control, alt]): (VIRTUAL_KEY, [bool; 3])) {
        assert_eq!(control, alt, "characters need both or none, which is AltGr");
        let with = [(shift, Key::Shift), (alt, Key::AltGr)];
        let with: Vec<Key> = with.into_iter().filter(|w| w.0).map(|w| w.1).collect();
        for k in &with {
            self.key(*k, true);
        }
        self.virtual_key(key, true);
        self.virtual_key(key, false);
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
        vec![("us", "World 🌍"), ("de", "Grüße @ 5€"), ("us(intl)", "Olé, mañana"), ("ru", "Привет")]
    }
    /// Switches the app to another layout, as the button in the taskbar does.
    pub fn set_layout(&mut self, app: &mut Running, name: &'static str) {
        let id = match name {
            "de" => w!("00000407"),
            "us(intl)" => w!("00020409"),
            "ru" => w!("00000419"),
            _ => w!("00000409"),
        };
        let window = find(crate::app::TITLE).expect("the window is still there");
        // SAFETY: the name of the layout ends with a zero. The rest has no conditions.
        let layout = unsafe {
            let layout = LoadKeyboardLayoutW(id, 0);
            PostMessageW(window, WM_INPUTLANGCHANGEREQUEST, 0, layout as isize);
            layout
        };
        let current = || {
            // SAFETY: no conditions. A window that is gone has no thread.
            unsafe { GetKeyboardLayout(GetWindowThreadProcessId(window, null_mut())) }
        };
        if let Err(e) = until("the layout", || (current() == layout).then_some(())) {
            println!("        {name}: {e}, {layout:?}, but it is {:?}", current());
        }
        let _ = app.catch_up();
        self.layout = (layout, name);
    }

    // ---- windows -------------------------------------------------------------

    pub fn look(&mut self, _: &mut Running, title: &str) -> Option<Seen> {
        let window = find(title)?;
        let (mut r, mut at) = (RECT::default(), POINT::default());
        // SAFETY: a window that has gone in the meantime makes the calls fail, and both
        // structures live long enough.
        unsafe {
            if IsWindowVisible(window) == 0 || GetClientRect(window, &mut r) == 0 {
                return None;
            }
            ClientToScreen(window, &mut at);
            let (w, h) = (r.right as f64, r.bottom as f64);
            let maximized = IsZoomed(window) != 0;
            Some(Seen {
                x: at.x as f64,
                y: at.y as f64,
                w,
                h,
                scale: GetDpiForWindow(window) as f64 / 96.0,
                active: GetForegroundWindow() == window,
                minimized: IsIconic(window) != 0,
                maximized,
                fullscreen: !maximized && (w, h) == self.screen(),
            })
        }
    }
    /// Brings the main window back after it was minimised, as the taskbar does.
    pub fn restore(&mut self, _: &mut Running) {
        let window = find(crate::app::TITLE).expect("the window is still there");
        // SAFETY: no conditions.
        unsafe {
            ShowWindowAsync(window, SW_RESTORE);
            SetForegroundWindow(window);
        }
    }
    /// Whether windows have menus of the system.
    /// Only macOS has a bar with the menus of apps.
    pub fn place_of_menu(&self, _app: u32, _title: &str) -> Option<(f64, f64)> {
        None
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
    pub fn choose_first(&mut self) {}
    pub fn has_menus(&self) -> bool {
        true
    }
    /// Whether the app shows one.
    pub fn has_menu(&self, app: u32) -> bool {
        let mut last = null_mut();
        loop {
            let mut owner = 0;
            // SAFETY: the name ends with a zero, and `owner` lives long enough.
            unsafe {
                last = FindWindowExW(null_mut(), last, w!("#32768"), null());
                GetWindowThreadProcessId(last, &mut owner);
                if last.is_null() || owner == app && IsWindowVisible(last) != 0 {
                    return !last.is_null();
                }
            }
        }
    }
    pub fn screen(&self) -> (f64, f64) {
        // SAFETY: no conditions.
        unsafe { (GetSystemMetrics(SM_CXSCREEN) as f64, GetSystemMetrics(SM_CYSCREEN) as f64) }
    }
    /// Changes what all apps should look like. Returns whether that is possible.
    pub fn set_dark(&mut self, on: bool) -> bool {
        let light = !on as u32;
        // SAFETY: all strings end with a zero, and the value has the size given.
        unsafe {
            let set = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                w!("AppsUseLightTheme"),
                REG_DWORD,
                (&raw const light).cast(),
                4,
            );
            let news = w!("ImmersiveColorSet") as isize;
            SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, news, SMTO_ABORTIFHUNG, 2000, null_mut());
            set == 0
        }
    }
    /// Saves a picture of the screen.
    pub fn photo(&self, name: &str) {
        let project = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let _ = crate::steps::picture(name);
        let r = std::process::Command::new("powershell")
            .args(["-ExecutionPolicy", "Bypass", "-File", ".github/screenshot.ps1", &format!("out/{name}.png")])
            .current_dir(project)
            .status();
        if !r.is_ok_and(|s| s.success()) {
            println!("        no picture");
        }
    }
}
