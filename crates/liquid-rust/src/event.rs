//! Input events as widgets see them. Positions are logical window coordinates.
//!
//! In a right-to-left interface they are counted from the right edge of the window, and
//! the left and right arrow keys are swapped, so that a widget need not know. See
//! [`View::direction`](crate::View::direction).

use crate::words::tr;
use crate::{Point, Rect};

pub use winit::keyboard::{Key, NamedKey};
pub use winit::window::CursorIcon as Cursor;

/// Held modifier keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    /// Either Shift key.
    pub shift: bool,
    /// Either Control key.
    pub ctrl: bool,
    /// Either Alt key, which is Option on macOS.
    pub alt: bool,
    /// Command on macOS, the Windows key or Super elsewhere.
    pub meta: bool,
}
impl Modifiers {
    /// No key held.
    pub const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false, meta: false };
    /// The platform's main shortcut key: Command on macOS, Control elsewhere.
    pub fn command(&self) -> bool {
        if cfg!(target_os = "macos") { self.meta } else { self.ctrl }
    }
    /// Only the main shortcut key held.
    pub const COMMAND: Modifiers = if cfg!(target_os = "macos") {
        Modifiers { meta: true, ..Modifiers::NONE }
    } else {
        Modifiers { ctrl: true, ..Modifiers::NONE }
    };
    /// Only Shift held.
    pub const SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::NONE };
    /// Moves by word in text: Option on macOS, Control elsewhere.
    pub fn word(&self) -> bool {
        if cfg!(target_os = "macos") { self.alt } else { self.ctrl }
    }
}

/// A button of the mouse. Touching counts as the primary one.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PointerButton {
    #[default]
    Primary,
    Secondary,
    Middle,
    Back,
    Forward,
}

/// Where the pointer is and what it does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerEvent {
    /// In window coordinates.
    pub pos: Point,
    /// The button that was pressed or released.
    pub button: PointerButton,
    /// 1 for a click, 2 for a double click and so on.
    pub clicks: u32,
    /// The modifier keys held at the time.
    pub mods: Modifiers,
    /// Whether it is a finger.
    pub touch: bool,
}

/// A turn of the wheel, or fingers that move on a trackpad or screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelEvent {
    /// Where the pointer is, in window coordinates.
    pub pos: Point,
    /// How far the content should move, in logical pixels.
    pub delta: Point,
    /// Comes from a trackpad or touch screen instead of a notched wheel.
    pub precise: bool,
    /// Always [`WheelPhase::Moved`] for a notched wheel.
    pub phase: WheelPhase,
    /// The modifier keys held at the time.
    pub mods: Modifiers,
}
/// Where a [`WheelEvent`] is within a gesture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WheelPhase {
    /// Fingers have touched the trackpad.
    Began,
    /// On macOS and Windows, some of these come after `Ended`, while the system lets the
    /// content coast.
    #[default]
    Moved,
    /// Fingers were lifted. A touch screen reports its release velocity in `delta`,
    /// in pixels per second.
    Ended,
}

/// A key that was pressed or released.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyEvent {
    /// Which key.
    pub key: Key,
    /// Text the key press produces, if any.
    pub text: Option<String>,
    /// The modifier keys held at the time.
    pub mods: Modifiers,
    /// Whether the key is held down and repeats itself.
    pub repeat: bool,
}
impl KeyEvent {
    /// With the left and right arrow keys swapped.
    pub(crate) fn mirrored(&self) -> KeyEvent {
        let key = match self.key {
            Key::Named(NamedKey::ArrowLeft) => Key::Named(NamedKey::ArrowRight),
            Key::Named(NamedKey::ArrowRight) => Key::Named(NamedKey::ArrowLeft),
            _ => self.key.clone(),
        };
        KeyEvent { key, ..self.clone() }
    }
    /// Whether it is this key, whatever is held along with it.
    pub fn is(&self, k: NamedKey) -> bool {
        self.key == Key::Named(k)
    }
    /// Space or Enter without modifiers, which presses the focused control.
    pub fn is_activation(&self) -> bool {
        (self.is(NamedKey::Space) || self.is(NamedKey::Enter)) && !(self.mods.ctrl || self.mods.alt || self.mods.meta)
    }
    pub(crate) fn is_arrow(&self) -> bool {
        use NamedKey::*;
        [ArrowUp, ArrowDown, ArrowLeft, ArrowRight].into_iter().any(|k| self.is(k))
    }
}

/// Input method composition, used to type languages such as Japanese.
#[derive(Clone, Debug, PartialEq)]
pub enum ImeEvent {
    /// Text being composed and the selected byte range within it.
    Preedit(String, Option<(usize, usize)>),
    /// Text that is finished and replaces what was being composed.
    Commit(String),
}

/// How far a key scrolls.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollStep {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Start,
    End,
}
impl ScrollStep {
    /// What a key does that nobody has a better use for.
    pub(crate) fn of(k: &KeyEvent, mac: bool) -> Option<ScrollStep> {
        use ScrollStep::*;
        let Key::Named(n) = &k.key else { return None };
        let Modifiers { shift, ctrl, alt, meta } = k.mods;
        let m = (shift, ctrl, alt, meta);
        Some(match (n, m) {
            (NamedKey::Space, (false, false, false, false)) => PageDown,
            (NamedKey::Space, (true, false, false, false)) => PageUp,
            (NamedKey::ArrowUp, (false, false, false, true)) if mac => Start,
            (NamedKey::ArrowDown, (false, false, false, true)) if mac => End,
            (NamedKey::ArrowUp, (false, false, true, false)) if mac => PageUp,
            (NamedKey::ArrowDown, (false, false, true, false)) if mac => PageDown,
            (NamedKey::Home, (false, true, false, false)) if !mac => Start,
            (NamedKey::End, (false, true, false, false)) if !mac => End,
            _ if k.mods != Modifiers::NONE => return None,
            (NamedKey::ArrowUp, _) => Up,
            (NamedKey::ArrowDown, _) => Down,
            (NamedKey::ArrowLeft, _) => Left,
            (NamedKey::ArrowRight, _) => Right,
            (NamedKey::PageUp, _) => PageUp,
            (NamedKey::PageDown, _) => PageDown,
            (NamedKey::Home, _) => Start,
            (NamedKey::End, _) => End,
            _ => return None,
        })
    }
}

/// Something a widget may react to.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A button was pressed or a finger put down.
    PointerDown(PointerEvent),
    /// The pointer moved over the widget, or anywhere while it is captured.
    PointerMove(PointerEvent),
    /// A button was released or a finger lifted.
    PointerUp(PointerEvent),
    /// The press was taken over, for example because a touch turned into scrolling.
    PointerCancel,
    /// Sent to every widget under the pointer; does not bubble.
    PointerEnter,
    /// The pointer has left the widget.
    PointerLeave,
    /// The wheel was turned, or fingers moved on a trackpad.
    Wheel(WheelEvent),
    /// A key such as Page Down or Space that neither the focused widget, nor those around it,
    /// nor any shortcut wanted. What scrolls calls [`ScrollState::step`](crate::ScrollState::step).
    Scroll(ScrollStep),
    /// Relative zoom from a pinch, or from the wheel while Control is held on Windows and
    /// Linux. 0.1 means 10 percent larger. The wheel scrolls if nothing stops this event.
    Pinch(Point, f32),
    /// A key was pressed, or repeats itself.
    KeyDown(KeyEvent),
    /// A key was released.
    KeyUp(KeyEvent),
    /// An input method composes text.
    Ime(ImeEvent),
    /// The widget has received keyboard focus.
    FocusIn,
    /// The widget has lost keyboard focus.
    FocusOut,
    /// Assistive technology asked to press the widget.
    Activate,
    /// Assistive technology asked for one step up or down.
    Increment,
    /// Assistive technology asked for one step down.
    Decrement,
    /// Assistive technology set a value directly.
    SetValue(String),
    /// Assistive technology typed or dictated something in place of the selection.
    ReplaceSelection(String),
    /// Assistive technology moved the caret or selected text. The positions are in the
    /// text runs that the widget described.
    SelectText(accesskit::TextSelection),
    /// Bubbles up from a widget that should become visible.
    ScrollIntoView(Rect),
    /// Sent to the widget that owns an overlay when it should close.
    OverlayDismissed(u64),
    /// Files that are held over the window, or none when they have left it again.
    FilesHovered(Vec<std::path::PathBuf>),
    /// Files dropped on the window.
    FilesDropped(Point, Vec<std::path::PathBuf>),
}
impl Event {
    /// The event with its position somewhere else, if it has one.
    pub(crate) fn moved(&self, to: impl Fn(Point) -> Point) -> Event {
        let pointer = |p: &PointerEvent| PointerEvent { pos: to(p.pos), ..*p };
        match self {
            Event::PointerDown(p) => Event::PointerDown(pointer(p)),
            Event::PointerMove(p) => Event::PointerMove(pointer(p)),
            Event::PointerUp(p) => Event::PointerUp(pointer(p)),
            Event::Wheel(w) => Event::Wheel(WheelEvent { pos: to(w.pos), ..*w }),
            Event::Pinch(p, k) => Event::Pinch(to(*p), *k),
            Event::FilesDropped(p, f) => Event::FilesDropped(to(*p), f.clone()),
            other => other.clone(),
        }
    }
    /// The event as it looks in a mirrored window that is `width` wide: positions change
    /// sides, and the left and right arrow keys change places.
    pub(crate) fn mirrored(&self, width: f32) -> Event {
        let pointer = |p: &PointerEvent| PointerEvent { pos: p.pos.mirrored(width), ..*p };
        match self {
            Event::PointerDown(p) => Event::PointerDown(pointer(p)),
            Event::PointerMove(p) => Event::PointerMove(pointer(p)),
            Event::PointerUp(p) => Event::PointerUp(pointer(p)),
            Event::Wheel(w) => {
                Event::Wheel(WheelEvent { pos: w.pos.mirrored(width), delta: w.delta.mirrored(0.0), ..*w })
            }
            Event::Scroll(ScrollStep::Left) => Event::Scroll(ScrollStep::Right),
            Event::Scroll(ScrollStep::Right) => Event::Scroll(ScrollStep::Left),
            Event::Pinch(p, k) => Event::Pinch(p.mirrored(width), *k),
            Event::KeyDown(k) => Event::KeyDown(k.mirrored()),
            Event::KeyUp(k) => Event::KeyUp(k.mirrored()),
            Event::ScrollIntoView(r) => Event::ScrollIntoView(r.mirrored(width)),
            Event::FilesDropped(p, f) => Event::FilesDropped(p.mirrored(width), f.clone()),
            other => other.clone(),
        }
    }
}

/// A key combination such as Command-S.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    /// The key that comes last.
    pub key: Key,
    /// The keys to hold.
    pub mods: Modifiers,
}
impl Shortcut {
    /// Parses a description like `"cmd+shift+s"`. `cmd` means Command on macOS and
    /// Control elsewhere; `ctrl`, `alt`, `shift` and `meta` are literal.
    pub fn parse(s: &str) -> Option<Self> {
        let mut mods = Modifiers::NONE;
        let mut key = None;
        for part in s.split('+').map(str::trim) {
            let lower = part.to_lowercase();
            match lower.as_str() {
                "cmd" | "command" | "cmdorctrl" => {
                    if cfg!(target_os = "macos") {
                        mods.meta = true
                    } else {
                        mods.ctrl = true
                    }
                }
                "ctrl" | "control" => mods.ctrl = true,
                "alt" | "option" => mods.alt = true,
                "shift" => mods.shift = true,
                "meta" | "super" | "win" => mods.meta = true,
                _ if key.is_some() => return None,
                other => key = Some(parse_key(other)?),
            }
        }
        Some(Shortcut { key: key?, mods })
    }
    /// Whether the key event is this combination.
    pub fn matches(&self, e: &KeyEvent) -> bool {
        let mut mods = e.mods;
        let same = match (&self.key, &e.key) {
            (Key::Character(a), Key::Character(b)) => {
                // Whether a symbol such as `+` needs Shift depends on the keyboard layout.
                if !a.chars().any(char::is_alphanumeric) {
                    mods.shift = self.mods.shift;
                }
                a.to_lowercase() == b.to_lowercase()
            }
            (a, b) => a == b,
        };
        same && self.mods == mods
    }
    /// The combination as menus show it: symbols on macOS, and elsewhere what is written on
    /// keyboards in the language of the user.
    pub fn label(&self) -> String {
        let mac = cfg!(target_os = "macos");
        let same = |sym: &str, word: &str| if mac { sym } else { word }.to_owned();
        let name = |sym: &str, word: &str| if mac { sym.to_owned() } else { tr(word) };
        let m = &self.mods;
        let held = [
            m.ctrl.then(|| name("⌃", "Ctrl")),
            // These are on all keyboards.
            m.alt.then(|| same("⌥", "Alt")),
            m.shift.then(|| name("⇧", "Shift")),
            m.meta.then(|| same("⌘", if cfg!(windows) { "Win" } else { "Super" })),
        ];
        let mut parts: Vec<String> = held.into_iter().flatten().collect();
        parts.push(match &self.key {
            Key::Character(c) => c.to_uppercase(),
            Key::Named(n) => match n {
                NamedKey::Enter => name("↩", "Enter"),
                NamedKey::Escape => name("⎋", "Esc"),
                NamedKey::Backspace => name("⌫", "Backspace"),
                NamedKey::Delete => name("⌦", "Del"),
                NamedKey::Tab => same("⇥", "Tab"),
                NamedKey::Home => name("↖", "Home"),
                NamedKey::End => name("↘", "End"),
                NamedKey::PageUp => name("⇞", "Page Up"),
                NamedKey::PageDown => name("⇟", "Page Down"),
                NamedKey::Space => tr("Space"),
                NamedKey::ArrowUp => "↑".into(),
                NamedKey::ArrowDown => "↓".into(),
                NamedKey::ArrowLeft => "←".into(),
                NamedKey::ArrowRight => "→".into(),
                other => format!("{other:?}"),
            },
            other => format!("{other:?}"),
        });
        parts.join(if mac { "" } else { "+" })
    }
}

fn parse_key(s: &str) -> Option<Key> {
    let named = match s {
        "enter" | "return" => NamedKey::Enter,
        "escape" | "esc" => NamedKey::Escape,
        "space" => NamedKey::Space,
        "tab" => NamedKey::Tab,
        "backspace" => NamedKey::Backspace,
        "delete" | "del" => NamedKey::Delete,
        "up" => NamedKey::ArrowUp,
        "down" => NamedKey::ArrowDown,
        "left" => NamedKey::ArrowLeft,
        "right" => NamedKey::ArrowRight,
        "home" => NamedKey::Home,
        "end" => NamedKey::End,
        "pageup" => NamedKey::PageUp,
        "pagedown" => NamedKey::PageDown,
        "f1" => NamedKey::F1,
        "f2" => NamedKey::F2,
        "f3" => NamedKey::F3,
        "f4" => NamedKey::F4,
        "f5" => NamedKey::F5,
        "f6" => NamedKey::F6,
        "f7" => NamedKey::F7,
        "f8" => NamedKey::F8,
        "f9" => NamedKey::F9,
        "f10" => NamedKey::F10,
        "f11" => NamedKey::F11,
        "f12" => NamedKey::F12,
        "plus" => return Some(Key::Character("+".into())),
        _ if s.chars().count() == 1 => return Some(Key::Character(s.into())),
        _ => return None,
    };
    Some(Key::Named(named))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_parse_and_match() {
        let s = Shortcut::parse("cmd+shift+S").unwrap();
        let mods = Modifiers { shift: true, ..Modifiers::COMMAND };
        let e = |k: &str, mods| KeyEvent { key: Key::Character(k.into()), text: None, mods, repeat: false };
        assert!(s.matches(&e("S", mods)));
        assert!(s.matches(&e("s", mods)));
        assert!(!s.matches(&e("s", Modifiers::COMMAND)));
        assert!(Shortcut::parse("cmd+").is_none());
        assert!(Shortcut::parse("a+b").is_none());
        assert_eq!(Shortcut::parse("f5").unwrap().key, Key::Named(NamedKey::F5));
    }
}
