//! # Liquid-Rust
//!
//! A native, GPU-rendered UI toolkit with liquid glass for macOS, Windows and Linux.
//!
//! An app is a state value and a function that describes the interface for it. When a
//! callback changes the state, the function runs again and the window updates.
//!
//! ```no_run
//! use liquid_rust::*;
//!
//! struct Counter {
//!     count: i32,
//! }
//!
//! fn view(app: &Counter, _: &ViewCx) -> El<Counter> {
//!     column((
//!         text(app.count.to_string()).large_title(),
//!         button("Add one").prominent().on_press(|app: &mut Counter, _| app.count += 1),
//!     ))
//!     .items(Align::Center)
//!     .center()
//! }
//!
//! fn main() -> Result<(), AppError> {
//!     App::new(Counter { count: 0 }, view).title("Counter").run()
//! }
//! ```
//!
//! Every component is a function in this crate, such as [`button`], [`lazy_list`] or
//! [`split_view`], and its options are methods on what the function returns. What any view can
//! do, such as [`padding`](View::padding) or [`sheet`](View::sheet), is in [`View`]. Callbacks
//! get a [`Cx`] to reach the window and the system, view functions a [`ViewCx`] to ask about
//! them, and tests run in a [`Harness`].
//!
//! The [guide](https://github.com/yappologistic/liquid-rust-kit/blob/main/docs/guide.md) goes through
//! all of this, and the [list of components](https://github.com/yappologistic/liquid-rust-kit/blob/main/docs/components.md)
//! has everything there is on one page.

#![warn(missing_docs)]

mod app;
#[cfg(not(any(windows, target_os = "macos")))]
mod at_spi;
mod core;
mod el;
mod event;
mod files;
mod fold;
mod harness;
mod history;
#[allow(missing_docs)]
pub mod icons;
mod links;
mod locale;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(test, target_os = "macos"))]
mod menus;
mod overlay;
mod places;
mod sides;
mod system;
mod theme;
mod too_late;
mod ui;
mod view;
#[cfg(not(any(windows, target_os = "macos")))]
mod wayland;
mod wheel;
mod widgets;
#[cfg(windows)]
mod windows;
mod words;
#[cfg(not(any(windows, target_os = "macos")))]
mod x11;

pub use accesskit;
pub use liquid_render::{
    Animatable, Animated, Color, ContentMode, Corners, Edge, FontFace, FrameStats, Glass, GlassShape, GlassStyle, Gpu,
    GpuError, Gradient, GradientKind, Icon, Image, ImageError, Insets, LayoutDirection, Paint, Pixels, Point, Rect,
    Renderer, Scene, Size, Spring, TextAlign, TextBrush, TextLayout, TextOptions, TextSpan, TextStyle, TextSystem,
    Vec2, WindowSurface, parley, pt, rect, size,
};

#[doc(hidden)]
pub use liquid_render::Drawn;

pub use crate::core::{Command, Cx, Input, Proxy, Settings, TouchPhase, Work};
pub use app::{App, AppError, Backdrop, TitleBar, WindowOptions};
pub use el::{AccessCx, Action, Align, BuildCx, Constraints, El, EventCx, Id, LayoutCx, OnChange, PaintCx, Widget};
pub use event::{
    Cursor, Event, ImeEvent, Key, KeyEvent, Modifiers, NamedKey, PointerButton, PointerEvent, ScrollStep, Shortcut,
    WheelEvent, WheelPhase,
};
pub use files::{FileDialog, FileDialogKind};
pub use harness::{Found, Harness};
pub use history::History;
pub use locale::Locale;
pub use overlay::{AnchorAlign, Overlay, Placement, Transition, key_of};
pub use places::data_folder;
pub use system::SystemSettings;
pub use theme::{Appearance, Colors, ControlSize, Env, Theme, Typography};
#[doc(hidden)]
pub use too_late::Component;
pub use ui::ViewCx;
pub use view::{Binding, Children, View, action};
pub use widgets::badge::*;
pub use widgets::button::*;
pub use widgets::color_picker::*;
pub use widgets::date_picker::*;
pub use widgets::dialog::*;
pub use widgets::list::*;
pub use widgets::list_detail::{ListDetail, list_detail};
pub use widgets::memo::*;
pub use widgets::menu::*;
pub use widgets::modifiers::*;
pub use widgets::navigation::*;
pub use widgets::outline::*;
pub use widgets::palette::{CommandPalette, command_palette};
pub use widgets::progress::*;
pub use widgets::scroll::*;
pub use widgets::segmented::*;
pub use widgets::selection_area::*;
pub use widgets::slider::*;
pub use widgets::split::*;
pub use widgets::stack::*;
pub use widgets::state::*;
pub use widgets::table::*;
pub use widgets::text::*;
pub use widgets::text_editor::*;
pub use widgets::text_field::*;
pub use widgets::toast::*;
pub use widgets::toggle::*;
pub use widgets::wheel_picker::*;
pub use widgets::window::*;
pub use words::{BUILT_IN_WORDS, translate};

/// Compiles the code in the documentation.
#[cfg(doctest)]
mod documentation {
    #[doc = include_str!("../../../README.md")]
    struct Readme;
    #[doc = include_str!("../../../docs/guide.md")]
    struct Guide;
    #[doc = include_str!("../../../docs/platforms.md")]
    struct Platforms;
    #[doc = include_str!("../../../docs/custom-widgets.md")]
    struct CustomWidgets;
}
