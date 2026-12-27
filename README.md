# Liquid-Rust

A native UI toolkit for **macOS, Windows and Linux**, written in Rust and drawn on the GPU.
Its glass bends, blurs and tints whatever is behind it, live, and what is on it stays readable.

![The gallery app in use: lenses of glass are dragged over a sunset, menus and sheets open, photos scroll, a card is dragged, and light turns into dark](docs/images/film.webp)

- **Complete.** Around 80 components, from buttons to tables with a million rows, sheets,
  date pickers and charts. 2,212 icons and a typeface are built in.
- **Native.** One file of about 20 MB. No browser, no JavaScript, no C++ toolkit to install.
- **At home.** On macOS, menus appear at the top of the screen. Files are opened and saved with
  the dialogs of the system, and windows, shortcuts and scrolling behave as they do elsewhere.
- **Fast.** Laying out and drawing a screen of 180 elements takes the processor about
  0.05 ms. The graphics card only draws what has changed, and an idle window uses no CPU
  at all.
- **For everyone.** Keyboard, touch, screen readers, input methods, light and dark, large
  text, reduced motion and transparency, high contrast.
- **For everywhere.** Components speak 29 languages, also from right to left, and write dates
  and numbers as people do where the user lives.

## Try it

You need [Rust](https://rustup.rs) 1.96 or newer, nothing else.

```sh
cargo run --release -p gallery
```

## Your first app

```toml
[dependencies]
liquid-rust = { git = "https://github.com/yappologistic/liquid-rust-kit" }
```

```rust,no_run
use liquid_rust::*;

struct Counter {
    count: i32,
}

fn view(app: &Counter, _: &ViewCx) -> El<Counter> {
    column((
        text(app.count.to_string()).large_title(),
        button("Add one").prominent().on_press(|app: &mut Counter, _| app.count += 1),
    ))
    .items(Align::Center)
    .center()
}

fn main() -> Result<(), AppError> {
    App::new(Counter { count: 0 }, view).title("Counter").run()
}
```

Your state is a plain struct. The view function describes the window for that state, and
runs again after every change. There are no signals, observers or lifetimes to think about.

## Documentation

- [Guide](docs/guide.md): state, layout, glass, navigation, lists, background work, tests
- [Components](docs/components.md): everything there is, on one page
- [Platforms](docs/platforms.md): what differs between systems, and how to ship
- [Custom widgets](docs/custom-widgets.md): your own drawing, layout and input
- `cargo doc --open -p liquid-rust`: the full reference

Read the first sections of the guide, then one of the [examples](crates/liquid-rust/examples)
that is close to what you have in mind:

| Example | Shows |
| --- | --- |
| `counter` | The app above |
| `expenses` | A form that checks what is typed, a table, charts, undo, saving to a file |
| `mail` | Three columns that turn into pages on a narrow window |
| `files`, `navigation`, `overlays`, `notes`, `controls` | Lists and trees; pages and bars; menus and dialogs; text; every control |

`cargo run -p liquid-rust --example expenses` starts one.

![A mail app in a wide window and on a narrow one](docs/images/mail.webp)

This is [one file of about 500 lines](crates/liquid-rust/examples/mail.rs), for wide and narrow
windows alike: `cargo run --release -p liquid-rust --example mail`.

![Pickers, menus and dialogs](docs/images/controls.webp)
![A board, progress and charts in dark mode](docs/images/dark.webp)

## What it cannot do

- Glass refracts the content of your own window. What is *behind* the window can only be
  blurred, and only by the operating system.
- It is for desktops: Windows, macOS and Linux. Phones, tablets and browsers are not supported.
- Notifications and tray icons are up to other crates. Printing is not covered either.
- Views can be dragged within a window, not to other windows or apps.
- `lazy_list`, `lazy_grid`, `table` and `outline` take any number of rows or cells. `grid` and
  `masonry` build everything in them, so keep those to a few hundred.
- `text_editor` styles parts of a text, but does not hold pictures or tables.
- Pictures are PNG or JPEG. There is no video, and no view for web pages.
- Dates follow the Gregorian calendar.
- Apple's fonts, symbols and logos are not included, because their licences do not allow
  it on other systems. Inter and Lucide take their place.

## Project layout

| Folder | Contents |
| --- | --- |
| `crates/liquid-rust` | The toolkit: components, layout, windows. Its `examples` are small complete apps |
| `crates/liquid-render` | The renderer: shapes, text, images, glass |
| `gallery` | An app that shows everything |

## Licence

Copyright (C) 2026 yappologistic

Liquid-Rust is free software under the [GNU General Public License, version 3](LICENSE). It
comes without any warranty. You may use, change and share it, also commercially. If you
distribute an app built with it, that app has to be under the same licence, with its source
code available to those who receive it.

## Third-party material

These come with the toolkit, so their notices have to be part of what you ship:

- [Inter](https://rsms.me/inter) typeface, SIL Open Font License: `crates/liquid-render/assets/Inter-OFL.txt`
- [Lucide](https://lucide.dev) icons, ISC and MIT licences: `crates/liquid-rust/LICENSE-LUCIDE`
- Names of months and weekdays and the customs of regions, from the [Unicode CLDR](https://cldr.unicode.org),
  Unicode License: `crates/liquid-rust/LICENSE-UNICODE`

This project is not affiliated with Apple.
