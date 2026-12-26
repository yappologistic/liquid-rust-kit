//! How things move: without jumps, the same at every frame rate, and only as long as needed.

mod film;

use film::*;
use liquid_rust::*;

#[derive(Default)]
struct S {
    on: bool,
    value: f32,
    choice: usize,
    path: Vec<u32>,
    open: bool,
    side: bool,
    info: bool,
    items: Vec<u32>,
    toasts: Toasts<S>,
}
type H = Harness<S>;

/// Scripts act this often, so that every frame rate can show each step on time.
const BEAT: f64 = 30.0;

fn harness(w: f32, h: f32, view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> H {
    let state = S { items: (0..30).collect(), value: 0.2, ..S::default() };
    // Fine pixels, so that rounding to them does not hide or feign anything.
    let mut h = Harness::with_size(state, w, h, view).scale(16.0);
    h.settle();
    h
}
fn mid(h: &H, label: &str) -> Point {
    h.get(label).rect.center()
}
fn touch(h: &mut H, phase: TouchPhase, pos: Point) {
    h.input(Input::Touch { id: 1, phase, pos });
}
fn press(h: &mut H, p: Point) {
    h.move_to(p);
    h.press();
}
/// A click that is over before a frame could show it.
fn click(h: &mut H, label: &str) {
    press(h, mid(h, label));
    h.release();
}
fn lines(name: &str, n: u32) -> El<S> {
    column((0..n).map(|i| text(format!("{name} {i}"))).collect::<Vec<_>>()).el()
}

/// An interface and what happens to it, beat by beat.
struct Scene {
    name: &'static str,
    make: fn() -> H,
    act: fn(&mut H, u32),
}

fn controls() -> H {
    harness(400.0, 420.0, |s, _| {
        column((
            button("Go").icon(icons::PLUS).on_press(|_: &mut S, _| {}),
            toggle("Wifi", bind!(s.on)),
            slider(0.0..=1.0, bind!(s.value)).label("Volume").width(200.0),
            segmented([(0, "One"), (1, "Two"), (2, "Three")], bind!(s.choice)),
            tab_bar(
                [tab(0, icons::HOUSE, "Home"), tab(1, icons::HEART, "Saved"), tab(2, icons::USER, "Me")],
                bind!(s.choice),
            ),
            progress_bar(s.value),
            page_dots(12, bind!(s.choice)),
        ))
        .gap(12.0)
        .center()
    })
}
fn stack() -> H {
    harness(400.0, 500.0, |s, _| {
        let push = |n: u32| button(format!("Open {n}")).on_press(move |s: &mut S, _| s.path.push(n));
        let root = scroll_page("Home", column((push(1), lines("home", 40))));
        navigation_stack(bind!(s.path), root, move |n| {
            scroll_page(toolbar(format!("Page {n}")), column((push(n + 1), lines("line", 40))))
        })
        .el()
    })
}
fn split(width: f32) -> H {
    harness(width, 500.0, |s, _| {
        split_view(lines("side", 5), scroll_page("Page", text("Some words")))
            .shown(bind!(s.side))
            .inspector(text("details"), bind!(s.info))
            .el()
    })
}
fn list() -> H {
    harness(300.0, 400.0, |s, _| {
        lazy_list(s.items.len(), |s: &S, i| list_row(format!("row {}", s.items[i])))
            .row_key(|s: &S, i| s.items[i])
            .on_reorder(|s: &mut S, r, _| r.apply(&mut s.items))
            .swipe_actions(|_: &S, _| vec![swipe_action(icons::TRASH, "Delete").on_press(|_: &mut S, _| {})])
            .el()
    })
}
fn long_page() -> H {
    harness(300.0, 400.0, |_, _| scroll(lines("line", 60)).el())
}
fn sheet_from_below() -> H {
    harness(400.0, 600.0, |s, _| {
        button("Edit")
            .on_press(|s: &mut S, _| s.open = true)
            .sheet(s.open, |s: &mut S, _| s.open = false, || sheet(lines("line", 5)).title("Sheet").detents([0.5, 0.9]))
            .center()
    })
}
fn wheel() -> H {
    harness(300.0, 300.0, |s, _| {
        wheel_picker((0..30).map(|i| format!("o{i}")), bind!(s.choice)).label("Wheel").center()
    })
}

/// A stack of pages whose toolbars all have something else.
fn bars() -> H {
    harness(400.0, 500.0, |s, _| {
        let few = || toolbar_group((toolbar_button(icons::PLUS, "Add"), toolbar_button(icons::ELLIPSIS, "More")));
        let many = || {
            let like = toolbar_button(icons::HEART, "Like");
            toolbar_group((like, toolbar_button(icons::SHARE, "Share"), toolbar_button(icons::ELLIPSIS, "More")))
        };
        let push = |n: u32| button(format!("Open {n}")).on_press(move |s: &mut S, _| s.path.push(n));
        let root = toolbar("Home").inline_title().leading(icon_button(icons::MENU, "Side")).trailing(few());
        navigation_stack(bind!(s.path), scroll_page(root, column((push(1), lines("home", 40)))), move |n| {
            let bar = toolbar(format!("Page {n}")).inline_title();
            let bar = match n {
                1 => bar.trailing(icon_button(icons::SEARCH, "Find")).trailing(many()),
                2 => bar.trailing(button("Done").prominent()),
                _ => bar,
            };
            scroll_page(bar, column((push(n + 1), lines("line", 40))))
        })
        .el()
    })
}
/// A toolbar that has other controls while something is chosen.
fn choosing() -> H {
    harness(400.0, 300.0, |s, _| {
        let more = toolbar_button(icons::ELLIPSIS, "More");
        let bar = toolbar("Inbox").inline_title();
        let bar = if s.on {
            let few = (toolbar_button(icons::SHARE, "Share"), toolbar_button(icons::TRASH, "Delete"));
            bar.leading(button("Cancel")).trailing(toolbar_group(few)).trailing(toolbar_group(more))
        } else {
            bar.trailing(toolbar_group((toolbar_button(icons::SEARCH, "Find"), more)))
        };
        scroll_page(bar, lines("line", 40)).el()
    })
}
/// Forward and back in a stack of pages.
fn wander(h: &mut H, beat: u32) {
    match beat {
        2 => click(h, "Open 1"),
        30 => {
            h.update(|s| s.path.push(2));
        }
        // Back before the page has arrived, and forth again.
        35 => {
            h.update(|s| s.path.pop());
        }
        39 => {
            h.update(|s| s.path.push(3));
        }
        70 => {
            h.update(|s| s.path.clear());
        }
        _ => {}
    }
}

const SCENES: &[Scene] = &[
    Scene {
        name: "controls that are clicked",
        make: controls,
        act: |h, beat| match beat {
            2 => press(h, mid(h, "Go")),
            6 => h.release(),
            // Too short for a frame to show it.
            20 => click(h, "Go"),
            30 => click(h, "Wifi"),
            // And back before it has arrived.
            33 => click(h, "Wifi"),
            45 => click(h, "Three"),
            48 => click(h, "One"),
            60 => click(h, "Me"),
            64 => click(h, "Saved"),
            75 => {
                h.update(|s| s.value = 0.9);
            }
            79 => {
                h.update(|s| s.value = 0.4);
            }
            _ => {}
        },
    },
    Scene {
        name: "menu",
        make: || {
            harness(500.0, 400.0, |_, _| {
                let sub = menu([menu_item::<S>("Mail"), menu_item("Link")]);
                let items =
                    [menu_item::<S>("New").icon(icons::PLUS), menu_item("Share").submenu(sub), menu_item("Close")];
                menu_button("File", menu(items)).position_in(Align::Start, Align::Start)
            })
        },
        act: |h, beat| match beat {
            2 => click(h, "File"),
            20 => h.move_to(mid(h, "Share")),
            50 => {
                h.key(NamedKey::Escape);
                h.key(NamedKey::Escape);
            }
            70 => click(h, "File"),
            73 => h.key(NamedKey::Escape),
            _ => {}
        },
    },
    Scene {
        name: "menus from a bar",
        make: || {
            harness(500.0, 400.0, |_, _| {
                let more = || menu([menu_item::<S>("Copy"), menu_item("Share"), menu_item("Close")]);
                let sort = || menu([menu_item::<S>("Name"), menu_item("Date").icon(icons::CALENDAR)]);
                let group = toolbar_group((
                    menu_button(toolbar_button(icons::ARROW_DOWN_UP, "Sort"), sort()),
                    menu_button(toolbar_button(icons::ELLIPSIS, "More"), more()),
                ));
                scroll_page(toolbar("Songs").trailing(group), menu_button("Here", more())).el()
            })
        },
        act: |h, beat| match beat {
            2 => click(h, "Sort"),
            // Back before it is open, and open again before it is closed.
            5 | 30 | 60 | 73 => h.key(NamedKey::Escape),
            8 => click(h, "Sort"),
            33 => click(h, "More"),
            70 => click(h, "Here"),
            _ => {}
        },
    },
    Scene {
        name: "sheet",
        make: sheet_from_below,
        act: |h, beat| match beat {
            2 => click(h, "Edit"),
            30 => h.key(NamedKey::Escape),
            60 => click(h, "Edit"),
            65 => h.key(NamedKey::Escape),
            _ => {}
        },
    },
    Scene {
        name: "alert and popover",
        make: || {
            harness(500.0, 500.0, |s, _| {
                column((
                    button("Ask").on_press(|s: &mut S, _| s.open = true).alert(
                        s.open,
                        |s: &mut S, _| s.open = false,
                        || dialog("Delete?").destructive_action("Delete", |_, _| {}).cancel("Keep"),
                    ),
                    button("Info").on_press(|s: &mut S, _| s.on = true).popover(
                        s.on,
                        |s: &mut S, _| s.on = false,
                        || popover("Only you can see this."),
                    ),
                ))
                .center()
            })
        },
        act: |h, beat| match beat {
            2 => click(h, "Ask"),
            25 | 65 => h.key(NamedKey::Escape),
            40 => click(h, "Info"),
            _ => {}
        },
    },
    Scene {
        name: "toasts",
        make: || harness(500.0, 500.0, |s, _| layers((text("page"), toasts(&s.toasts, |s| &mut s.toasts))).el()),
        act: |h, beat| {
            if matches!(beat, 2 | 15 | 20) {
                h.update(|s| {
                    s.toasts.push(toast(format!("Toast {beat}")).icon(icons::TRASH).seconds(1.0));
                });
            }
        },
    },
    Scene { name: "pages", make: stack, act: wander },
    Scene { name: "pages with bars", make: bars, act: wander },
    Scene {
        name: "choosing",
        make: choosing,
        act: |h, beat| {
            if matches!(beat, 2 | 40 | 43 | 46) {
                h.update(|s| s.on ^= true);
            }
        },
    },
    Scene { name: "sidebar", make: || split(1100.0), act: show_and_hide },
    Scene { name: "drawer", make: || split(500.0), act: show_and_hide },
    Scene {
        name: "rows",
        make: list,
        act: |h, beat| match beat {
            2 => {
                h.update(|s| s.items.insert(2, 100));
            }
            20 => {
                h.update(|s| s.items.remove(4));
            }
            24 => {
                h.update(|s| s.items.remove(1));
            }
            _ => {}
        },
    },
    Scene {
        name: "calendar",
        make: || harness(400.0, 400.0, |_, _| calendar(Date::new(2024, 5, 7).unwrap()).center()),
        act: |h, beat| {
            if matches!(beat, 2 | 30 | 34) {
                click(h, "Next");
            }
        },
    },
];
fn show_and_hide(h: &mut H, beat: u32) {
    match beat {
        2 | 60 => h.update(|s| s.side = true),
        30 | 65 => h.update(|s| s.side = false),
        90 => h.update(|s| s.info = true),
        _ => {}
    }
}

/// A finger that moves along a line between two beats.
struct Gesture {
    name: &'static str,
    make: fn() -> H,
    from: Point,
    to: Point,
    beats: u32,
}
const GESTURES: &[Gesture] = &[
    Gesture { name: "flick", make: long_page, from: pt(100.0, 350.0), to: pt(100.0, 250.0), beats: 5 },
    Gesture { name: "pull at the top", make: long_page, from: pt(100.0, 100.0), to: pt(100.0, 300.0), beats: 8 },
    Gesture { name: "row aside", make: list, from: pt(200.0, 150.0), to: pt(100.0, 150.0), beats: 8 },
    Gesture { name: "drum", make: wheel, from: pt(150.0, 150.0), to: pt(150.0, 90.0), beats: 5 },
    Gesture { name: "drum at its end", make: wheel, from: pt(150.0, 150.0), to: pt(150.0, 240.0), beats: 6 },
    Gesture {
        name: "sheet a little up",
        make: || opened(sheet_from_below(), "Edit"),
        from: pt(200.0, 310.0),
        to: pt(200.0, 230.0),
        beats: 5,
    },
    Gesture {
        name: "sheet away",
        make: || opened(sheet_from_below(), "Edit"),
        from: pt(200.0, 310.0),
        to: pt(200.0, 500.0),
        beats: 5,
    },
    Gesture {
        name: "page back",
        make: || opened(stack(), "Open 1"),
        from: pt(5.0, 200.0),
        to: pt(250.0, 200.0),
        beats: 8,
    },
    Gesture {
        name: "page not back",
        make: || opened(stack(), "Open 1"),
        from: pt(5.0, 200.0),
        to: pt(60.0, 200.0),
        beats: 14,
    },
    Gesture { name: "drawer", make: || split(500.0), from: pt(5.0, 200.0), to: pt(180.0, 200.0), beats: 8 },
];
fn opened(mut h: H, label: &str) -> H {
    h.click_label(label);
    h
}
impl Gesture {
    /// Moves the finger `k` of the way. It starts gently, as fingers do.
    fn act(&self, h: &mut H, t: f64) {
        let beats = t * BEAT - 2.0;
        let k = beats / self.beats as f64;
        let near = |x: f64| (beats - x).abs() < 1e-6;
        if near(0.0) {
            touch(h, TouchPhase::Down, self.from);
        } else if near(self.beats as f64) {
            touch(h, TouchPhase::Up, self.to);
        } else if (0.0..1.0).contains(&k) {
            let k = if k < 0.5 { k * k * 4.0 / 3.0 } else { (4.0 * k - 1.0) / 3.0 };
            touch(h, TouchPhase::Move, self.from.lerp(self.to, k as f32));
        }
    }
}

fn on_beat(t: f64) -> Option<u32> {
    let beat = (t * BEAT).round();
    ((t * BEAT - beat).abs() < 1e-6).then_some(beat as u32)
}
fn play(s: &Scene, h: &mut H, hz: f64) -> Film {
    film(h, hz, 4.0, |h, t| {
        if let Some(b) = on_beat(t) {
            (s.act)(h, b);
        }
    })
}

/// Shapes that cannot help it: what is not in the list is wrong.
fn is_expected(scene: &str, what: &str) -> bool {
    match scene {
        // The highlight is there as soon as the pointer is.
        "menu" | "menus from a bar" => !what.starts_with("speed"),
        // A new title and a wider one, so what follows it is elsewhere.
        "calendar" => what.contains("20.4 alpha") || what.contains("icon "),
        // The edge of a page that covers another one from here on.
        s if s.starts_with("page") => what.contains(" 0.") && what.contains(",0.0 400.0x500.0 "),
        _ => false,
    }
}

#[test]
fn nothing_jumps() {
    let mut out = String::new();
    for s in SCENES {
        let f = play(s, &mut (s.make)(), FINE);
        for f in f.flaws(320.0).iter().filter(|f| !is_expected(s.name, &f.what)) {
            out += &format!("{}: {:.4} {}\n", s.name, f.time, f.what);
        }
    }
    assert!(out.is_empty(), "{out}");
}

#[test]
fn gestures_go_on_from_where_the_finger_leaves_them() {
    let mut out = String::new();
    for g in GESTURES {
        let f = film(&mut (g.make)(), FINE, 3.0, |h, t| g.act(h, t));
        for f in f.flaws(420.0).iter().filter(|f| !is_expected(g.name, &f.what)) {
            out += &format!("{}: {:.4} {}\n", g.name, f.time, f.what);
        }
    }
    assert!(out.is_empty(), "{out}");
}

#[test]
fn every_frame_rate_shows_the_same() {
    let mut out = String::new();
    let mut compare = |name: &str, play: &dyn Fn(f64) -> Film| {
        let slow = [30.0, 60.0, 120.0].map(play);
        let fine = play(240.0);
        for f in slow {
            let (d, what) = f.differs(&fine);
            // The submenu opens after a delay, and at this rate the frame for that is late.
            if d > 0.75 + 36.0 / f.hz as f32 && !(name == "menu" && f.hz < 60.0) {
                out += &format!("{name} at {} Hz is off by {d:.2} px at {what}\n", f.hz);
            }
        }
    };
    for s in SCENES {
        compare(s.name, &|hz| play(s, &mut (s.make)(), hz));
    }
    for g in GESTURES {
        // The finger is where it is at each beat, however many frames there are.
        let act = |h: &mut H, t: f64| {
            if on_beat(t).is_some() {
                g.act(h, t)
            }
        };
        compare(g.name, &|hz| film(&mut (g.make)(), hz, 3.0, act));
    }
    assert!(out.is_empty(), "{out}");
}

#[test]
fn everything_comes_to_rest() {
    for s in SCENES {
        let mut h = (s.make)();
        play(s, &mut h, 60.0);
        h.settle();
        assert!(!h.is_animating(), "{}", s.name);
    }
    for g in GESTURES {
        let mut h = (g.make)();
        film(&mut h, 60.0, 3.0, |h, t| g.act(h, t));
        h.settle();
        assert!(!h.is_animating(), "{}", g.name);
    }
}

#[test]
fn reduced_motion_only_fades() {
    let mut out = String::new();
    for s in SCENES {
        let mut h = (s.make)();
        h.settings(Settings { reduce_motion: true, ..Settings::default() });
        let f = play(s, &mut h, 120.0);
        // Things may be elsewhere at once, but not travel there.
        let mut run = 0;
        for n in 1..f.frames.len() {
            let Some(what) = f.moves(n) else {
                run = 0;
                continue;
            };
            run += 1;
            if run == 3 {
                out += &format!("{}: {:.3} {what}\n", s.name, f.seconds(n));
            }
        }
    }
    assert!(out.is_empty(), "{out}");
}

#[test]
fn motion_is_mirrored_from_right_to_left() {
    let mut out = String::new();
    let mut compare = |name: &str, make: fn() -> H, act: &dyn Fn(&mut H, f64, bool)| {
        let mut h = make();
        let plain = film(&mut h, 60.0, 3.0, |h, t| act(h, t, false));
        let mut h = make();
        h.settings(Settings { direction: Some(LayoutDirection::RightToLeft), ..Settings::default() });
        let turned = film(&mut h, 60.0, 3.0, |h, t| act(h, t, true));
        // Whole points are rounded towards the other side.
        let (d, what) = plain.differs(&turned.mirrored());
        if d > 1.0 {
            out += &format!("{name} is off by {d:.2} px at {what}\n");
        }
    };
    for s in SCENES {
        compare(s.name, s.make, &|h, t, _| {
            if let Some(b) = on_beat(t) {
                (s.act)(h, b);
            }
        });
    }
    for g in GESTURES {
        compare(g.name, g.make, &|h, t, turned| {
            let w = if turned { Some(h.size().w) } else { None };
            let side = |p: Point| w.map_or(p, |w| p.mirrored(w));
            Gesture { from: side(g.from), to: side(g.to), ..*g }.act(h, t)
        });
    }
    assert!(out.is_empty(), "{out}");
}

#[test]
fn a_menu_flows_out_of_its_button_and_back() {
    let make = |prominent: bool| {
        harness(400.0, 300.0, move |_, _| {
            let b = button("File");
            let b = if prominent { b.prominent() } else { b };
            menu_button(b, menu([menu_item::<S>("New"), menu_item("Share"), menu_item("Close")])).center()
        })
    };
    let glass = |h: &H| h.drawn().into_iter().filter(|d| d.kind == "glass").map(|d| d.rect).collect::<Vec<_>>();
    let mut h = make(false);
    let button = glass(&h)[0];
    let near = |a: Rect, b: Rect| edges(a).iter().zip(edges(b)).all(|(a, b)| (a - b).abs() < 6.0);
    click(&mut h, "File");
    h.step(1.0 / 240.0);
    let first = glass(&h);
    assert!(first.len() == 2 && near(first[0], button) && near(first[1], button), "{first:?}");
    // One edge leads, and all of them only ever go one way until they are nearly there.
    let mut last = first[1];
    for _ in 0..40 {
        h.step(1.0 / 240.0);
        let r = glass(&h)[1];
        assert!(r.y >= last.y && r.bottom() > last.bottom() && r.w >= last.w, "{r:?} after {last:?}");
        last = r;
    }
    h.settle();
    h.key(NamedKey::Escape);
    let mut end = Rect::ZERO;
    while h.is_animating() {
        h.step(1.0 / 240.0);
        end = glass(&h).get(1).copied().unwrap_or(end);
    }
    assert!(near(end, button), "{end:?} is not {button:?}");
    // It would lose its colour, so the menu starts beside it.
    let mut h = make(true);
    let button = glass(&h)[0];
    click(&mut h, "File");
    h.step(1.0 / 60.0);
    assert!(!glass(&h)[1].intersects(&button));
}

#[test]
fn a_menu_takes_no_other_glass_when_its_button_has_gone() {
    let mut h = harness(400.0, 300.0, |s, _| {
        let files = menu_button(button("File"), menu([menu_item("Delete").on_select(|s: &mut S, _| s.choice = 1)]));
        column((button("Other").width(120.0), gap(60.0), (s.choice == 0).then_some(files))).padding(20.0)
    });
    // Its glass has to be beneath its label, which cannot be read otherwise.
    let other =
        |h: &H| h.drawn().iter().filter(|d| d.rect.y < 60.0 && d.alpha > 0.0).map(|d| d.kind).collect::<Vec<_>>();
    let before = other(&h);
    click(&mut h, "File");
    h.settle();
    click(&mut h, "Delete");
    let mut frames = 0;
    while h.is_animating() {
        h.step(1.0 / 60.0);
        frames += 1;
        assert_eq!(other(&h), before, "in frame {frames}");
    }
    assert!(frames > 5);
}

#[test]
fn an_alert_comes_from_what_was_clicked() {
    let ask = || dialog("Delete?").destructive_action("Delete", |s: &mut S, _| s.on = true).cancel("Keep");
    let make = move || {
        harness(700.0, 500.0, move |s, _| {
            let b = button("Ask").on_press(|s: &mut S, _| s.open = true).position_in(Align::Start, Align::End);
            // The alert belongs to the page, as it often does, and Delete also takes the button away.
            layers(((!s.on).then_some(b),)).alert(s.open, |s: &mut S, _| s.open = false, ask)
        })
    };
    let glass = |h: &H| h.drawn().into_iter().rfind(|d| d.kind == "glass" && d.rect.w > 1.0).map(|d| d.rect);
    let middle = pt(350.0, 250.0);
    let mut h = make();
    let button = h.get("Ask").rect;
    let near = |r: Rect| edges(r).iter().zip(edges(button)).all(|(a, b)| (a - b).abs() < 8.0);
    click(&mut h, "Ask");
    h.step(1.0 / 240.0);
    let mut last = glass(&h).unwrap();
    assert!(near(last), "{last:?}");
    while h.is_animating() {
        h.step(1.0 / 240.0);
        let r = glass(&h).unwrap();
        assert!(r.center().distance(middle) <= last.center().distance(middle) + 0.1, "{r:?} after {last:?}");
        last = r;
    }
    assert!(last.center().distance(middle) < 1.0);
    // And back.
    let leave = |h: &mut H| {
        let mut end = Rect::ZERO;
        while h.is_animating() {
            end = glass(h).unwrap_or(end);
            h.step(1.0 / 240.0);
        }
        end
    };
    h.key(NamedKey::Escape);
    let end = leave(&mut h);
    assert!(near(end), "{end:?}");
    // The button is gone, so there is nothing to go back to.
    click(&mut h, "Ask");
    h.settle();
    click(&mut h, "Delete");
    assert!(leave(&mut h).center().distance(middle) < 1.0);
    // Nobody has clicked anything.
    let mut h = make();
    h.run(1.0);
    h.update(|s| s.open = true);
    h.step(1.0 / 60.0);
    assert!(glass(&h).unwrap().center().distance(middle) < 1.0);
}

#[test]
fn toolbars_stay_while_pages_move() {
    let icon = |h: &H, i: Icon| {
        let mut l = harness(50.0, 50.0, move |_, _| icon(i).el());
        l.settle();
        let id = l.drawn()[0].id;
        h.drawn().into_iter().filter(|d| d.id == id && d.alpha > 0.01).collect::<Vec<_>>()
    };
    let mut h = bars();
    let home = icon(&h, icons::ELLIPSIS)[0].clone();
    for push in [true, false] {
        h.update(|s| if push { s.path.push(1) } else { s.path.clear() });
        while h.is_animating() {
            h.step(1.0 / 120.0);
            // What both have is there all the time, once.
            let there = icon(&h, icons::ELLIPSIS);
            assert!(there.len() == 1 && there[0].alpha == home.alpha, "{there:?}");
            assert!((there[0].rect.center() - home.rect.center()).length() < 14.0, "{there:?}");
        }
    }
    // The button can be pressed where it is seen, as soon as it can be seen.
    h.update(|s| s.path.push(1));
    h.run(0.2);
    let seen = h.drawn().into_iter().find(|d| d.kind == "icon" && d.alpha > 0.1 && d.rect.x < 40.0);
    let back = seen.unwrap().rect.center();
    press(&mut h, back);
    h.release();
    assert!(h.state.path.is_empty());
}

#[test]
fn a_toolbar_that_always_changes_can_be_read() {
    let mut h = harness(500.0, 300.0, |s, _| {
        let left = button(format!("{} left", s.choice)).on_press(|_: &mut S, _| {});
        fixed_page(toolbar("Copy").trailing(left), text("Files")).el()
    });
    let resting = h.drawn().len();
    let mut readable = 0;
    for _ in 0..200 {
        h.update(|s| s.choice += 1);
        h.run(0.05);
        let drawn = h.drawn();
        assert!(drawn.len() < resting + 12, "{} things instead of {resting}", drawn.len());
        let labels = drawn.iter().filter(|d| d.kind == "text" && d.rect.x > 350.0);
        readable += labels.filter(|d| d.alpha > 0.8).count().min(1);
    }
    assert!(readable > 40, "it could be read {readable} times");
}

#[test]
fn there_is_a_title_all_the_time_while_pages_move() {
    let mut h = bars();
    for path in [vec![1], vec![1, 2], vec![]] {
        h.update(|s| s.path = path);
        while h.is_animating() {
            h.step(1.0 / 120.0);
            let titles = |d: &Drawn| d.kind == "text" && d.rect.y < 50.0 && (140.0..260.0).contains(&d.rect.center().x);
            let seen: Vec<_> = h.drawn().into_iter().filter(titles).collect();
            assert!(seen.iter().map(|d| d.alpha).sum::<f32>() > 0.75, "{seen:?}");
            // The new one never covers the old one.
            assert!(seen.len() < 2 || !seen[0].rect.intersects(&seen[1].rect), "{seen:?}");
        }
    }
}

/// The largest picture of a label or icon that can be seen.
fn largest(h: &H, kind: &str, rest: Rect) -> f32 {
    let same = |d: &&Drawn| d.kind == kind && d.alpha > 0.9 && (d.rect.w / d.rect.h - rest.w / rest.h).abs() < 0.01;
    h.drawn().iter().filter(same).map(|d| d.rect.w).fold(0.0, f32::max)
}

#[test]
fn a_selection_that_moves_is_a_lens() {
    let mut h = harness(400.0, 200.0, |s, _| {
        let tabs = [tab(0, icons::HOUSE, "Home"), tab(1, icons::HEART, "Saved"), tab(2, icons::USER, "Me")];
        column((segmented([(0, "One"), (1, "Two"), (2, "Three")], bind!(s.choice)), tab_bar(tabs, bind!(s.choice))))
            .center()
    });
    let drawn = h.drawn();
    let text = drawn.iter().rfind(|d| d.kind == "text" && d.rect.y < 100.0).unwrap().rect;
    let icon = drawn.iter().rfind(|d| d.kind == "icon").unwrap().rect;
    // While it is held, on its way by itself, and not any more once it has arrived.
    for (label, kind, rest) in [("One", "text", text), ("Home", "icon", icon)] {
        let p = mid(&h, label);
        press(&mut h, p);
        h.run(0.4);
        let held = largest(&h, kind, rest);
        assert!(held > rest.w * 1.1 && held < rest.w * 1.2, "{label}: {held} instead of {}", rest.w);
        h.release();
        h.settle();
        assert_eq!(largest(&h, kind, rest), rest.w, "{label}");
    }
    let glass = |h: &H| h.drawn().iter().filter(|d| d.kind == "glass").count();
    let resting = glass(&h);
    h.update(|s| s.choice = 2);
    h.run(0.15);
    assert_eq!(glass(&h), resting + 2);
    h.settle();
    assert_eq!(glass(&h), resting);
}

#[test]
fn a_lens_shows_tabs_in_one_colour_up_to_its_rim() {
    let view = |s: &S, _: &ViewCx| {
        let tabs = [tab(0, icons::HOUSE, "Home"), tab(1, icons::HEART, "Saved"), tab(2, icons::USER, "Me")];
        tab_bar(tabs, bind!(s.choice)).center().background(Color::hex(0x7A2020), 0.0)
    };
    let mut h = Harness::with_size(S::default(), 400.0, 120.0, view).scale(2.0).dark();
    h.settle();
    let (home, saved) = (mid(&h, "Home"), mid(&h, "Saved"));
    press(&mut h, home);
    // Its rim goes through the house and the heart.
    h.move_to(home.lerp(saved, 0.5));
    h.settle();
    let lens = h.drawn().into_iter().rfind(|d| d.kind == "glass").unwrap().rect.expand(-3.0);
    let p = h.render();
    let round = lens.h / 2.0;
    let inside =
        |at: Point| (at - pt(at.x.clamp(lens.x + round, lens.right() - round), lens.center().y)).length() < round;
    for (x, y) in (0..p.height).flat_map(|y| (0..p.width).map(move |x| (x, y))) {
        let [r, g, b, _] = p.get(x, y);
        let at = pt(x as f32, y as f32) / 2.0;
        assert!(!inside(at) || r.min(g).min(b) < 190, "white at {at:?}: {r} {g} {b}");
    }
}

/// The widest glass and the brightest light of the frames that follow.
fn swell(h: &mut H, frames: usize) -> f32 {
    let glass = |h: &H| h.drawn().iter().filter(|d| d.kind == "glass").map(|d| d.rect.w).fold(0.0, f32::max);
    (0..frames).fold(0.0, |w, _| {
        h.step(1.0 / 60.0);
        glass(h).max(w)
    })
}

#[test]
fn glass_answers_to_every_press_and_to_a_pull() {
    let make = || harness(300.0, 200.0, |_, _| button("Go").on_press(|_: &mut S, _| {}).width(100.0).center());
    // On the very next frame.
    let mut h = make();
    let p = mid(&h, "Go");
    press(&mut h, p);
    assert!(swell(&mut h, 1) > 100.1);
    h.settle();
    let held = swell(&mut h, 1);
    // It stretches towards the pointer, but not far, and then goes back.
    h.move_to(p + pt(48.0, 0.0));
    let pulled = swell(&mut h, 30);
    assert!(pulled > held + 1.0 && pulled < held + 6.0, "{held} {pulled}");
    h.release();
    h.settle();
    assert_eq!(swell(&mut h, 1), 100.0);
    // Also if the press is over before a frame shows it, or comes from the keyboard.
    click(&mut h, "Go");
    assert!(swell(&mut h, 20) > 101.0);
    h.settle();
    h.key(NamedKey::Tab);
    h.key(NamedKey::Enter);
    assert!(swell(&mut h, 20) > 101.0);
    h.settle();
    assert_eq!(swell(&mut h, 1), 100.0);
}

#[test]
fn text_does_not_snap_into_place_when_scaling_ends() {
    for scale in [1.0, 2.0] {
        let items = || menu([menu_item::<S>("New document").icon(icons::PLUS), menu_item("Share"), menu_item("Close")]);
        let view = move |_: &S, _: &ViewCx| menu_button("File", items()).position_in(Align::Start, Align::Start);
        let mut h = Harness::with_size(S::default(), 300.0, 220.0, view).scale(scale);
        h.settle();
        click(&mut h, "File");
        // By then it only creeps up to its size.
        h.run(0.42);
        let mut before = h.render();
        while h.is_animating() {
            h.step(1.0 / 120.0);
            let now = h.render();
            let most = now.data.iter().zip(&before.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            assert!(most < 40, "a pixel changes by {most} at {scale}x");
            before = now;
        }
    }
}

#[test]
fn light_and_dark_pass_into_each_other() {
    let mut h = harness(200.0, 100.0, |_, _| text("Hello").center()).scale(1.0);
    let light = h.render().get(5, 5)[0];
    h.input(Input::System(SystemSettings { appearance: Appearance::Dark, ..Default::default() }));
    let mut seen = vec![light];
    while h.is_animating() {
        h.step(1.0 / 60.0);
        seen.push(h.render().get(5, 5)[0]);
    }
    assert!(light > 200 && seen.last().is_some_and(|c| *c < 50));
    // The soft edge of the dark passes by. In a window this small that does not take long.
    assert!(seen.windows(2).all(|w| w[1] <= w[0] + 1 && w[0] - w[1].min(w[0]) < 100), "{seen:?}");
    assert!((8..60).contains(&seen.len()));
}

#[test]
fn what_light_and_dark_have_in_common_stays() {
    let picture = |_: &S, _: &ViewCx| spacer().background(Color::hex(0x3080C0), 0.0).el();
    let mut h = harness(60.0, 40.0, picture).scale(1.0);
    let before = h.render();
    h.input(Input::System(SystemSettings { appearance: Appearance::Dark, ..Default::default() }));
    let mut frames = 0;
    while h.is_animating() {
        h.step(1.0 / 60.0);
        frames += 1;
        if frames == 6 {
            // Changing one's mind halfway makes no difference.
            h.input(Input::System(SystemSettings { appearance: Appearance::Light, ..Default::default() }));
        }
        let now = h.render();
        let most = now.data.iter().zip(&before.data).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(most <= Some(1), "{most:?} in frame {frames}");
    }
    assert!(frames > 12);
}
