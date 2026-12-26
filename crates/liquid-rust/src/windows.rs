//! What winit does not tell about wheels and trackpads on Windows. Trackpads send the same
//! messages as wheels there, only with small parts of a notch.

use std::cell::Cell;
use std::ffi::c_void;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
use windows_sys::Win32::UI::Input::{GetCurrentInputMessageSource, IMDT_TOUCHPAD, INPUT_MESSAGE_SOURCE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MSG, SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SystemParametersInfoW, WM_MOUSEWHEEL,
};
use winit::event_loop::EventLoopBuilder;
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::Size;
use crate::wheel::NOTCH;

thread_local! {
    /// Whether the message at hand comes from two fingers that pinch.
    static PINCHES: Cell<bool> = const { Cell::new(false) };
}

/// Looks at messages before winit does. For apps that know nothing of pinches, Windows turns
/// them into turns of the wheel with Control, which nobody holds then.
pub(crate) fn look_for_pinches<T>(b: &mut EventLoopBuilder<T>) {
    const MK_CONTROL: usize = 8;
    b.with_msg_hook(|m: *const c_void| {
        // SAFETY: winit passes the message that it has just received.
        let m = unsafe { &*m.cast::<MSG>() };
        // SAFETY: no conditions.
        let held = || unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
        PINCHES.set(m.message == WM_MOUSEWHEEL && m.wParam & MK_CONTROL != 0 && !held());
        false
    });
}
pub(crate) fn pinches() -> bool {
    PINCHES.get()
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

#[cfg(test)]
mod tests {
    use super::per_notch;

    #[test]
    fn a_notch_goes_by_the_setting() {
        assert_eq!([0, 3, 6].map(|n| per_notch(n, 900.0)), [0.0, 1.0, 2.0]);
        assert_eq!(per_notch(u32::MAX, 900.0), 12.0);
    }
}
