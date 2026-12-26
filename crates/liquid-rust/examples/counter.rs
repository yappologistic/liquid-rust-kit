//! The smallest useful app.
//!
//! `cargo run -p liquid-rust --example counter`

use liquid_rust::*;

struct Counter {
    count: i32,
}

fn view(app: &Counter, _: &ViewCx) -> El<Counter> {
    column((
        text(app.count.to_string()).large_title().tabular(),
        row((
            icon_button(icons::MINUS, "Remove one").on_press(|app: &mut Counter, _| app.count -= 1),
            button("Add one").icon(icons::PLUS).prominent().on_press(|app: &mut Counter, _| app.count += 1),
        )),
    ))
    .gap(16.0)
    .items(Align::Center)
    .center()
}

fn main() -> Result<(), AppError> {
    App::new(Counter { count: 0 }, view).title("Counter").size(360.0, 240.0).run()
}
