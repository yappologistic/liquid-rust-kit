//! The renderer behind Liquid-Rust.
//!
//! Build a [`Scene`] out of shapes, text, icons, images and glass, then hand it to a
//! [`Renderer`]. It draws to a window surface or, for tests and exports, straight to
//! pixels with [`Renderer::render_to_image`].

#![warn(missing_docs)]

mod anim;
mod atlas;
mod color;
mod frame;
mod geom;
mod gpu;
mod light;
mod pictures;
mod scene;
mod svg;
pub mod text;

pub use anim::{Animatable, Animated, Spring};
pub use color::Color;
pub use frame::FrameStats;
pub use geom::{Corners, Insets, LayoutDirection, Point, Rect, Size, Vec2, pt, rect, size};
pub use gpu::{Gpu, GpuError, Pixels, Renderer, WindowSurface};
#[doc(hidden)]
pub use scene::Drawn;
pub use scene::{ContentMode, Edge, Glass, GlassShape, GlassStyle, Gradient, GradientKind, Icon, Image, Paint, Scene};
pub use text::{FontFace, TextAlign, TextBrush, TextLayout, TextOptions, TextSpan, TextStyle, TextSystem};

/// What [`Image::decode`] and [`Pixels::save_png`] return if they fail.
pub use image::ImageError;
pub use parley;
pub use wgpu;
