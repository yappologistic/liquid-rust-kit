//! A pointer and a keyboard that only exist on the desktop.

use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, FromRawFd};
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_keyboard::{KeyState, KeymapFormat};
use wayland_client::protocol::wl_pointer::{Axis, AxisSource, ButtonState};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

struct Nothing;
impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Nothing: ignore WlSeat);
delegate_noop!(Nothing: ZwlrVirtualPointerManagerV1);
delegate_noop!(Nothing: ZwlrVirtualPointerV1);
delegate_noop!(Nothing: ZwpVirtualKeyboardManagerV1);
delegate_noop!(Nothing: ZwpVirtualKeyboardV1);

pub struct Hand {
    queue: EventQueue<Nothing>,
    pointer: ZwlrVirtualPointerV1,
    keyboard: ZwpVirtualKeyboardV1,
    start: Instant,
    screen: (f64, f64),
    /// What the keys of the keyboard are for.
    keys: Vec<char>,
}

impl Hand {
    /// `keys` are the characters that can be typed.
    pub fn new(screen: (f64, f64), keys: &str) -> Hand {
        let conn = Connection::connect_to_env().expect("a Wayland desktop");
        let (globals, queue) = registry_queue_init::<Nothing>(&conn).expect("it answers");
        let q = queue.handle();
        let pointers: ZwlrVirtualPointerManagerV1 = globals.bind(&q, 1..=1, ()).expect("virtual pointers");
        let keyboards: ZwpVirtualKeyboardManagerV1 = globals.bind(&q, 1..=1, ()).expect("virtual keyboards");
        let seat: WlSeat = globals.bind(&q, 1..=1, ()).expect("a seat");
        let keyboard = keyboards.create_virtual_keyboard(&seat, &q, ());
        let keys: Vec<char> = keys.chars().collect();
        let map = keymap(&keys);
        // SAFETY: the name ends with a zero, and the result is checked below.
        let fd = unsafe { libc::memfd_create(c"keymap".as_ptr(), libc::MFD_CLOEXEC) };
        assert!(fd >= 0, "no memory for the keys");
        // SAFETY: nobody else has it.
        let mut file = unsafe { File::from_raw_fd(fd) };
        file.write_all(map.as_bytes()).expect("there is room");
        keyboard.keymap(KeymapFormat::XkbV1 as u32, file.as_fd(), map.len() as u32);
        let pointer = pointers.create_virtual_pointer(Some(&seat), &q, ());
        let mut hand = Hand { queue, pointer, keyboard, start: Instant::now(), screen, keys };
        hand.done();
        hand
    }
    /// Waits until the desktop has taken note.
    fn done(&mut self) {
        self.queue.roundtrip(&mut Nothing).expect("the desktop is still there");
    }
    fn time(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }
    fn end_frame(&mut self) {
        self.pointer.frame();
        self.done();
    }

    pub fn point_at(&mut self, (x, y): (f64, f64)) {
        let (w, h) = self.screen;
        self.pointer.motion_absolute(self.time(), x as u32, y as u32, w as u32, h as u32);
        self.end_frame();
    }
    fn press(&mut self, state: ButtonState) {
        const LEFT: u32 = 0x110;
        self.pointer.button(self.time(), LEFT, state);
        self.end_frame();
    }
    pub fn click(&mut self) {
        self.press(ButtonState::Pressed);
        self.press(ButtonState::Released);
    }
    /// Holds the button on the way.
    pub fn drag(&mut self, (x, y): (f64, f64), (dx, dy): (f64, f64)) {
        self.point_at((x, y));
        self.press(ButtonState::Pressed);
        for i in 1..=10 {
            let part = i as f64 / 10.0;
            self.point_at((x + dx * part, y + dy * part));
            std::thread::sleep(Duration::from_millis(16));
        }
        self.press(ButtonState::Released);
    }
    /// Turns the wheel by notches, down if there are more than none.
    pub fn turn_wheel(&mut self, notches: i32) {
        self.pointer.axis_discrete(self.time(), Axis::VerticalScroll, 15.0 * notches as f64, notches);
        self.scrolled(AxisSource::Wheel);
    }
    /// Moves two fingers on a trackpad.
    pub fn slide(&mut self, axis: Axis, by: f64) {
        self.pointer.axis(self.time(), axis, by);
        self.scrolled(AxisSource::Finger);
    }
    pub fn lift(&mut self, axis: Axis) {
        self.pointer.axis_stop(self.time(), axis);
        self.scrolled(AxisSource::Finger);
    }
    fn scrolled(&mut self, with: AxisSource) {
        // For the axis named last, so this has to come after it.
        self.pointer.axis_source(with);
        self.end_frame();
    }

    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let key = self.keys.iter().position(|k| *k == c).expect("there is a key for it") as u32 + 1;
            self.keyboard.key(self.time(), key, KeyState::Pressed as u32);
            self.keyboard.key(self.time(), key, KeyState::Released as u32);
        }
        self.done();
    }
    /// Holds these modifiers and lets go of all others.
    pub fn hold(&mut self, modifiers: u32) {
        self.keyboard.modifiers(modifiers, 0, 0, 0);
        self.done();
    }
}

/// A keyboard with a key for each character, in the language of XKB. Its numbers are higher by
/// eight than those of the kernel.
fn keymap(keys: &[char]) -> String {
    let all = keys.iter().enumerate();
    let codes: String = all.clone().map(|(i, _)| format!("<K{i}> = {};\n", i + 9)).collect();
    let symbols: String = all.map(|(i, c)| format!("key <K{i}> {{ [ U{:04X} ] }};\n", *c as u32)).collect();
    format!(
        "xkb_keymap {{
        xkb_keycodes \"test\" {{ minimum = 8; maximum = 255; {codes} }};
        xkb_types \"test\" {{ include \"complete\" }};
        xkb_compatibility \"test\" {{ include \"complete\" }};
        xkb_symbols \"test\" {{ {symbols} }};
        }};\0"
    )
}
