#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gallery::{Gallery, view};
use liquid_rust::*;

fn main() -> Result<(), AppError> {
    App::new(Gallery::default(), view)
        .title("Liquid-Rust Gallery")
        .size(1120.0, 760.0)
        .min_size(360.0, 480.0)
        .integrated_title_bar()
        .run()
}
