# Platforms

|  | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Graphics | Metal | DirectX 12, Vulkan | Vulkan, OpenGL |
| Window system | | | Wayland and X11 |
| `Backdrop::Blurred` | Blurs the desktop | Acrylic on Windows 11, tinted elsewhere | Blurs on KDE, tinted elsewhere |
| Follows light and dark | Yes | Yes | Yes, on desktops with a settings portal, such as GNOME and KDE |
| Follows reduced motion and contrast | Yes | Yes | Yes, as above |
| Follows reduced transparency | Yes | Yes | There is no such setting |
| Follows the size of text | There is no such setting | Yes | Yes, on GNOME, and on X11 with the resolution |
| Follows the language and the region | Yes | Yes | Yes, from `LANG` and the like |
| Follows changes to the clock and the week | Yes | Yes | The clock, on GNOME |
| Rounded window corners | By the system | By the system on Windows 11 | By `window_frame` |
| Shadow of such windows | By the system | By the system | By `window_frame` |
| Screen readers | VoiceOver | Narrator, NVDA | Orca |
| `menu_bar(..)` | At the top of the screen | In the window | In the window |
| Dialogs for files, as `cx.pick_file(..)` | A sheet on the window | By the system | From the portal of the desktop, otherwise from `zenity` |
| `cmd` in shortcuts | Command | Ctrl | Ctrl |
| `.on_files_dropped(..)` | Yes | Yes | X11 only, as `winit` cannot do it on Wayland yet |
| How far the wheel scrolls | Faster turns go further | As set for the mouse, by lines or pages | 60 px each notch |
| Swipes on a trackpad, as on rows | Yes | Yes | Yes |
| Pull to refresh on a trackpad | Yes | No, as the system does not say when fingers leave | Yes |
| Pinching a trackpad | Yes | Yes | No, but the wheel with Ctrl does the same, as on Windows |
| Time for a double click | As in the settings | As in the settings | 0.4 seconds |
| Middle click in text | | | Pastes what was selected last, in any window |

Every change is built and tested on all three by the project's CI, which also opens the
gallery in a real window there and operates another one with the pointer and the keyboard, as
a person would. That uses software rendering, so judge smoothness and
battery use on real hardware.

## A window that is all yours

With `.integrated_title_bar()` the interface reaches the top of the window. `window_frame`
adds rounded corners and edges for resizing, and `.window_bar()` on a toolbar makes it move
the window and hold the window buttons:

```rust,no_run
use liquid_rust::*;

fn main() -> Result<(), AppError> {
    App::new((), |_: &(), _| {
        window_frame(scroll_page(toolbar("Notes").window_bar(), text("Hello"))).el()
    })
    .integrated_title_bar()
    .run()
}
```

On macOS the real window buttons stay where they are, and all of this leaves room for them.

The bar behaves as others do on the same system. A double click maximises the window, or does
what the user has chosen in the settings of macOS. A right click opens the menu of the window
on Windows and Linux, and Windows 11 offers its layouts at the button that maximises the
window. On macOS, Command with W, M and Control-F close, minimise and fill the
screen in every app; a shortcut of your own with the same keys goes first. Only Command with H
and Q always belong to the menu of the app, where Q asks `App::on_close` before it quits. *Quit*
in the Dock, and logging out, do not ask.

## Building

Rust is all you need, on every system. To build for Linux on a server without a desktop,
nothing changes: display and font libraries are loaded when the app starts, not when it is
built.

`cargo build --release` gives you one file to ship. On Linux, that of a small app has 36 MB. With
these settings it has 17 MB, and takes no longer to build:

```toml
[profile.release]
strip = true
lto = true
codegen-units = 1
panic = "abort" # A panic ends the app, also one in the background.
```

For Windows, start `main.rs` with
`#![windows_subsystem = "windows"]` so that no console opens. `App::icon` sets the icon of
windows, and `App::id` connects them to your `.desktop` file on Linux. An installer, a macOS
app bundle and code signing are up to you; `cargo-bundle` and `cargo-packager` can help.

Liquid-Rust is under the GPL, version 3, and so is an app built with it once you distribute it:
offer its source code along with it, and include the licence and the
[notices of the typeface, the icons and the names in other languages](../README.md#third-party-material).

## Requirements

- A graphics driver from roughly the last ten years. Without one, Windows and most Linux
  systems fall back to software rendering, which works but is slow.
- With two graphics cards, the one that saves power is used. Start the app with
  `WGPU_POWER_PREF=high` to use the other.
- On Linux: a Vulkan or OpenGL driver, `libxkbcommon`, and `fontconfig` for text in scripts
  the built-in font does not cover. Desktop systems have these already.

## Known differences

- GNOME has no blur behind windows, so `Backdrop::Blurred` shows a tinted background there.
- On X11 a window without system decorations is 40 pixels larger on each side than your app
  knows, to hold its shadow and edges to grab. Clicks there go to what is behind. The window
  manager has to know `_GTK_FRAME_EXTENTS`, as those of GNOME, KDE, Xfce and MATE do. With
  others the shadow is left out.
- On X11 without a compositor, windows have square corners and no shadow.
- On Wayland such a window keeps its round corners and its shadow while it fills half of the
  screen, because `winit` does not tell when it does.
- On Wayland, pasting with a middle click needs a desktop with the data-control protocol.
  Elsewhere it goes through XWayland, which may only know about X11 apps.
- When a file is saved, macOS and Windows add the ending of the first filter to a name without
  one. Linux gives your app the name as it was typed.
- Without a portal and without `zenity`, Linux has no dialogs for files. Your app does not hear
  of it, as if the user had canceled, and the log says so.
- Screen readers get long texts in part: at least 128 lines before and after the caret, or
  fewer if they are very long. The part moves along with the caret.

## Not included

Tray icons, notifications and global shortcuts belong to the system rather than to your window.
Crates such as `tray-icon`, `notify-rust` and `global-hotkey` provide them; call blocking ones
from `cx.spawn`.

## Smoke tests

Set `LIQUID_EXIT_AFTER=5` and an app quits by itself after five seconds, with an error if it
could not show anything. This is useful for checking release builds.
