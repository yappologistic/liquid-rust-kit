//! What winit does not cover on Windows: wheels and trackpads, characters that other programs
//! type, and the choice of layouts that appears at the button that maximises a window.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::System::SystemServices::MK_LBUTTON;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL,
};
use windows_sys::Win32::UI::Input::{GetCurrentInputMessageSource, IMDT_TOUCHPAD, INPUT_MESSAGE_SOURCE};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HTMAXBUTTON, MSG, SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SystemParametersInfoW, WM_CHAR, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_NCHITTEST,
    WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
};
use winit::event_loop::EventLoopBuilder;
use winit::platform::windows::EventLoopBuilderExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::wheel::NOTCH;
use crate::{Rect, Size, pt};

thread_local! {
    /// Whether the message at hand comes from two fingers that pinch.
    static PINCHES: Cell<bool> = const { Cell::new(false) };
    /// The first half of a character, and whether its key has been let go since.
    static HALF: Cell<Option<(u16, bool)>> = const { Cell::new(None) };
    /// Characters that came in halves, for [`take_text`].
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    /// The buttons that maximise windows.
    static BUTTONS: RefCell<HashMap<HWND, Button>> = RefCell::default();
}

/// Looks at messages before winit does.
pub(crate) fn listen<T>(b: &mut EventLoopBuilder<T>) {
    b.with_msg_hook(|m: *const c_void| {
        // SAFETY: winit passes the message that it has just received.
        let m = unsafe { &*m.cast::<MSG>() };
        look_for_pinches(m);
        look_for_halves(m);
        false
    });
}
/// For apps that know nothing of pinches, Windows turns them into turns of the wheel with
/// Control, which nobody holds then.
fn look_for_pinches(m: &MSG) {
    const MK_CONTROL: usize = 8;
    // SAFETY: no conditions.
    let held = || unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
    PINCHES.set(m.message == WM_MOUSEWHEEL && m.wParam & MK_CONTROL != 0 && !held());
}
pub(crate) fn pinches() -> bool {
    PINCHES.get()
}
/// Programs type an emoji as two keys, one for each half in UTF-16. To winit neither is a
/// character. It only knows halves that belong to the same key.
fn look_for_halves(m: &MSG) {
    let half = m.wParam as u16;
    match m.message {
        WM_KEYDOWN | WM_KEYUP => HALF.set(HALF.get().map(|(first, _)| (first, true))),
        WM_CHAR if (0xd800..0xdc00).contains(&half) => HALF.set(Some((half, false))),
        WM_CHAR => {
            if let Some((first, true)) = HALF.take() {
                let whole = char::decode_utf16([first, half]).next();
                TEXT.with_borrow_mut(|t| t.extend(whole.and_then(Result::ok)));
            }
        }
        _ => {}
    }
}
/// What was typed since the last call that winit does not know about.
pub(crate) fn take_text() -> Option<String> {
    Some(TEXT.take()).filter(|t| !t.is_empty())
}

/// Whether the message at hand comes from a trackpad, going by how far it scrolls sideways.
pub(crate) fn is_trackpad(x: f32) -> bool {
    let mut from = INPUT_MESSAGE_SOURCE { deviceType: 0, originId: 0 };
    // SAFETY: `from` lives long enough.
    let known = unsafe { GetCurrentInputMessageSource(&mut from) } != 0;
    // Few wheels tilt, and those that do go by whole notches.
    known && from.deviceType == IMDT_TOUCHPAD || x.fract() != 0.0
}

/// How much a notch counts across and down, going by the settings of the mouse. One is what
/// Windows has set at first.
pub(crate) fn notch(window: Size) -> (f32, f32) {
    let get = |what, initial: u32| {
        let mut n = initial;
        // SAFETY: `n` has the size that both settings need.
        unsafe { SystemParametersInfoW(what, 0, (&raw mut n).cast(), 0) };
        n
    };
    let (chars, lines) = (get(SPI_GETWHEELSCROLLCHARS, 3), get(SPI_GETWHEELSCROLLLINES, 3));
    (chars as f32 / 3.0, per_notch(lines, window.h))
}
fn per_notch(lines: u32, height: f32) -> f32 {
    // This means one page at a time.
    if lines == u32::MAX { height * 0.8 / NOTCH } else { lines as f32 / 3.0 }
}

/// A button that maximises a window.
struct Button {
    /// In pixels.
    area: Option<Rect>,
    /// Whether the pointer is over it.
    hovered: bool,
}

/// Tells the system where the app draws the button that maximises the window. It offers
/// layouts there, as it does at the buttons that it draws itself.
pub(crate) fn set_maximize_button(w: &Window, area: Option<Rect>, scale: f32) {
    let Some(RawWindowHandle::Win32(h)) = w.window_handle().ok().map(|h| h.as_raw()) else { return };
    let area = area.map(|r| crate::rect(r.x * scale, r.y * scale, r.w * scale, r.h * scale));
    let window = h.hwnd.get() as HWND;
    let known = BUTTONS.with_borrow_mut(|all| match all.get_mut(&window) {
        Some(b) => {
            b.area = area;
            true
        }
        None => area.is_none() || all.insert(window, Button { area, hovered: false }).is_some(),
    });
    if !known {
        // SAFETY: the window belongs to this thread, and `on_message` removes itself before the
        // window is gone.
        unsafe { SetWindowSubclass(window, Some(on_message), 0, 0) };
    }
}

/// Where on the screen the pointer is belongs to the system once it knows of the button, and
/// winit hears nothing about it. This passes on what it needs.
unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: the system calls this with a valid window, and it goes on to the next procedure
    // with nothing but what that would get otherwise.
    let pass_on = |message, w, l| unsafe { DefSubclassProc(window, message, w, l) };
    let set_hovered =
        |on| BUTTONS.with_borrow_mut(|all| all.get_mut(&window).is_some_and(|b| std::mem::replace(&mut b.hovered, on)));
    let at = || {
        let mut p = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
        // SAFETY: `p` lives long enough.
        unsafe { ScreenToClient(window, &mut p) };
        p
    };
    let inside = || {
        let p = at();
        (p.y as isize) << 16 | (p.x as isize & 0xffff)
    };
    let on_button = w == HTMAXBUTTON as usize;
    match message {
        WM_NCHITTEST => {
            let p = at();
            let p = pt(p.x as f32, p.y as f32);
            let area = BUTTONS.with_borrow(|all| all.get(&window).and_then(|b| b.area));
            if area.is_some_and(|a| a.contains(p)) {
                return HTMAXBUTTON as LRESULT;
            }
        }
        WM_NCMOUSEMOVE if on_button => {
            set_hovered(true);
            pass_on(WM_MOUSEMOVE, 0, inside());
            let mut leaving = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            // SAFETY: it is valid and lives long enough. After winit's own request, because
            // only the last one counts.
            unsafe { TrackMouseEvent(&mut leaving) };
        }
        WM_NCMOUSEMOVE | WM_NCMOUSELEAVE => {
            if set_hovered(false) {
                pass_on(WM_MOUSELEAVE, 0, 0);
            }
        }
        // The pointer has left what the system takes for the inside, but not the window.
        WM_MOUSELEAVE if BUTTONS.with_borrow(|all| all.get(&window).is_some_and(|b| b.hovered)) => return 0,
        WM_MOUSEMOVE => {
            set_hovered(false);
        }
        // The system would draw a button of its own.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if on_button => {
            return pass_on(WM_LBUTTONDOWN, MK_LBUTTON as usize, inside());
        }
        WM_NCLBUTTONUP if on_button => return pass_on(WM_LBUTTONUP, 0, inside()),
        WM_NCDESTROY => {
            BUTTONS.with_borrow_mut(|all| all.remove(&window));
            // SAFETY: this is what was set above.
            unsafe { RemoveWindowSubclass(window, Some(on_message), 0) };
        }
        _ => {}
    }
    pass_on(message, w, l)
}

#[cfg(test)]
mod tests {
    use super::per_notch;

    #[test]
    fn a_notch_goes_by_the_setting() {
        assert_eq!([0, 3, 6].map(|n| per_notch(n, 900.0)), [0.0, 1.0, 2.0]);
        assert_eq!(per_notch(u32::MAX, 900.0), 12.0);
    }
}
