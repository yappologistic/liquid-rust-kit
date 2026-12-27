//! Operates a real window on Wayland, with a pointer and a keyboard that this program adds to
//! the desktop. The window fills the screen meanwhile, because desktops do not say where
//! windows are. For everything else see the test `desktop`.
//!
//! It does nothing unless `LIQUID_DESKTOP_TEST=1` is set, and needs a desktop made with
//! wlroots, such as labwc or Sway:
//!
//! ```sh
//! LIQUID_DESKTOP_TEST=1 WLR_BACKENDS=headless WLR_RENDERER=pixman \
//!     labwc -s "sh -c 'cargo test -p liquid-rust --test wayland; labwc --exit'"
//! ```

#[cfg(any(windows, target_os = "macos"))]
fn main() {}

#[path = "../desktop/app.rs"]
#[cfg(not(any(windows, target_os = "macos")))]
mod app;
#[path = "../desktop/running.rs"]
#[allow(dead_code, reason = "windows cannot be asked here, and the other test needs that")]
#[cfg(not(any(windows, target_os = "macos")))]
mod running;
#[cfg(not(any(windows, target_os = "macos")))]
mod virtual_input;

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--app") {
        return app::run(&args.next().expect("a file for the places of windows"));
    }
    let set = |name| std::env::var_os(name).is_some();
    if !set("LIQUID_DESKTOP_TEST") || !set("WAYLAND_DISPLAY") {
        return println!("skipped: this needs Wayland, and LIQUID_DESKTOP_TEST=1 to be set");
    }
    let places = std::env::temp_dir().join(format!("liquid-wayland-{}", std::process::id()));
    let mut app = running::Running::start(&places);
    let r = operate(&mut app);
    let _ = std::fs::remove_file(places);
    if let Err(e) = r {
        println!("FAILED: {e}\nthe app said last: {}", app.last().join(" | "));
        std::process::exit(1);
    }
    println!("ok");
}

#[cfg(not(any(windows, target_os = "macos")))]
fn operate(app: &mut running::Running) -> running::Result {
    use running::{expect, until};
    use wayland_client::protocol::wl_pointer::Axis;

    const TEXT: &str = "Grüße, 5 € 世界 🌍";
    const CONTROL: u32 = 4;

    app.wait("size", "720 480")?;
    app.wait("active", "true")?;
    app.tell("full screen");
    let screen = app.wait_for("size", "larger", |s| (s != "720 480").then(|| s.to_owned()))?;
    let screen = screen.split_once(' ').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
    let screen: (f64, f64) = screen.ok_or("no size")?;
    let mut hand = virtual_input::Hand::new(screen, &format!("{TEXT}k"));
    let middle = |app: &running::Running, name| app.numbers(name).map(|[x, y, w, h]| (x + w / 2.0, y + h / 2.0));

    // The app has to notice first that there is a pointer now.
    let list = middle(app, "list")?;
    until("the pointer", || {
        hand.point_at((list.0, list.1 + 1.0));
        hand.point_at(list);
        app.get("pointer")
    })?;
    let button = middle(app, "button")?;
    hand.point_at(button);
    hand.click();
    app.wait("clicks", "1")?;

    hand.point_at(middle(app, "probe")?);
    let mark = app.mark();
    hand.turn_wheel(1);
    app.wait_for("wheel", "a notch", |v| v.starts_with("Moved false 0 -60 ").then_some(()))?;
    expect(app.since(mark, "wheel").len() == 1, || "a notch came more than once".into())?;
    hand.slide(Axis::VerticalScroll, 7.0);
    app.wait_for("wheel", "a trackpad", |v| v.starts_with("Moved true 0 -7 ").then_some(()))?;
    hand.lift(Axis::VerticalScroll);
    app.wait_for("wheel", "the end of a gesture", |v| v.starts_with("Ended true ").then_some(()))?;
    hand.slide(Axis::VerticalScroll, 7.0);
    app.wait_for("wheel", "a trackpad again", |v| v.starts_with("Moved true 0 -7 ").then_some(()))?;
    // Wayland says no more once the pointer is gone, so the kit has to end it by itself.
    app.wait_for("wheel", "the end that nobody told", |v| v.starts_with("Ended true ").then_some(()))?;

    hand.point_at(list);
    hand.turn_wheel(1);
    app.wait("offset", "0 60")?;

    hand.point_at(middle(app, "rows")?);
    for _ in 0..10 {
        hand.slide(Axis::HorizontalScroll, 15.0);
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    hand.lift(Axis::HorizontalScroll);
    app.wait("removed", "row 1")?;

    hand.point_at(middle(app, "field")?);
    hand.click();
    app.wait("focus", "field")?;
    hand.type_text(TEXT);
    app.wait("text", TEXT)?;
    hand.hold(CONTROL);
    hand.type_text("k");
    hand.hold(0);
    app.wait("shortcut", "cmd+k")?;

    app.tell("full screen");
    app.wait("size", "720 480")?;

    // Desktops put new windows in the middle.
    app.draw()?;
    let corner = ((screen.0 - 720.0) / 2.0, (screen.1 - 480.0) / 2.0);
    let on_screen = |(x, y): (f64, f64)| (corner.0 + x, corner.1 + y);
    hand.drag(on_screen((717.0, 477.0)), (60.0, 40.0));
    // Counted from where the pointer is when the desktop begins.
    app.wait_for("size", "about 780 by 520", |s| {
        let (w, h) = s.split_once(' ')?;
        let (w, h): (f64, f64) = (w.parse().ok()?, h.parse().ok()?);
        ((750.0..=780.0).contains(&w) && (500.0..=520.0).contains(&h)).then_some(())
    })?;
    app.draw()?;
    hand.drag(on_screen(middle(app, "title")?), (-90.0, -30.0));
    let (x, y) = on_screen(middle(app, "button")?);
    // The first few pixels only show that it is a drag.
    until("the window to follow the pointer", || {
        hand.point_at((x - 80.0, y - 25.0));
        hand.click();
        app.get("clicks").filter(|c| c != "1")
    })?;
    app.tell("quit");
    let content = app.wait_for_end()?;
    expect(content, || "it did not end well".into())
}
