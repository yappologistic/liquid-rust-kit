//! Operates real windows the way people do: with the pointer and the keyboard, through the
//! operating system. What the app reports and what the system says about its windows has to
//! agree with that.
//!
//! It takes over the pointer, the keyboard, the clipboard and some settings of the desktop
//! that it runs on, so it does nothing unless `LIQUID_DESKTOP_TEST=1` is set. On Linux, give it
//! a desktop of its own:
//!
//! ```sh
//! LIQUID_DESKTOP_TEST=1 xvfb-run -s "-screen 0 1280x800x24" dbus-run-session \
//!     bash -c "xfwm4 & cargo test -p liquid-rust --test desktop"
//! ```
//!
//! Pictures of the screen land in `out/`: one at the end, and one of each step that failed.

mod app;
#[cfg(not(any(windows, target_os = "macos")))]
mod portal;
mod running;
mod steps;
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(not(any(windows, target_os = "macos")), path = "x11.rs")]
mod system;

/// Without the usual test harness, because windows need the main thread on macOS.
fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--app") {
        return app::run(&args.next().expect("a file for the places of windows"));
    }
    if std::env::var_os("LIQUID_DESKTOP_TEST").is_none() {
        return println!("skipped: this takes over the pointer and the keyboard. Set LIQUID_DESKTOP_TEST=1 to run it.");
    }
    std::process::exit(steps::run() as i32);
}
