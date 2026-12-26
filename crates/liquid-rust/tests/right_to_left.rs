//! Interfaces that run from right to left, for Arabic, Hebrew, Persian and so on.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use liquid_rust::accesskit::Role;
use liquid_rust::*;

#[allow(dead_code)]
#[path = "../examples/mail.rs"]
mod mail;

const RTL: LayoutDirection = LayoutDirection::RightToLeft;
const LTR: LayoutDirection = LayoutDirection::LeftToRight;

#[derive(Default)]
struct S {
    text: String,
    value: f32,
    range: (f32, f32),
    choice: usize,
    tab: usize,
    path: Vec<u32>,
    open: HashSet<u32>,
    picked: Option<u32>,
    date: Date,
    time: Time,
    items: Vec<u32>,
    side: bool,
    width: f32,
    log: Vec<String>,
}

fn harness(w: f32, h: f32, s: S, view: impl Fn(&S, &ViewCx) -> El<S> + 'static) -> Harness<S> {
    let mut h = Harness::with_size(s, w, h, view);
    h.settings(Settings { direction: Some(RTL), ..Default::default() });
    h.settle();
    h
}
fn add(l: &'static str) -> impl Fn(&mut S, &mut Cx) + 'static {
    move |s, _| s.log.push(l.into())
}
fn press(l: &'static str) -> Button<S> {
    button(l).on_press(add(l))
}
fn center(h: &Harness<S>, l: &str) -> Point {
    h.get(l).rect.center()
}
fn caret(h: &mut Harness<S>) -> Rect {
    h.settle();
    h.ime_area().unwrap()
}

// ---- layout ------------------------------------------------------------------

#[test]
fn everything_is_the_mirror_image_and_found_where_it_is_drawn() {
    let view = |_: &S, _: &ViewCx| {
        column((
            row((press("a"), press("b"), spacer(), press("c"))).gap(7.0),
            row((press("d"), press("e"))).padding(Insets { left: 40.0, ..Insets::ZERO }),
            press("f").align(Align::End),
            layers((press("g").position_in(Align::Start, Align::End), press("h").offset(90.0, 5.0))).flex(1.0),
        ))
        .items(Align::Stretch)
        .gap(9.0)
        .padding((12.0, 20.0))
        .el()
    };
    let mut ltr = Harness::with_size(S::default(), 401.0, 300.0, view);
    ltr.settle();
    let mut rtl = harness(401.0, 300.0, S::default(), view);
    assert_eq!(rtl.get("a").rect.right(), 401.0 - 12.0);
    for (l, r) in ltr.nodes().iter().zip(&rtl.nodes()).filter(|(l, _)| l.role == Role::Button) {
        assert_eq!((&l.label, l.rect.mirrored(401.0)), (&r.label, r.rect));
        // Near its two ends, so that a slip to one side would be noticed.
        rtl.click(pt(r.rect.x + 2.0, r.rect.center().y));
        rtl.click(pt(r.rect.right() - 2.0, r.rect.center().y));
        assert_eq!(rtl.state.log, [r.label.clone(), r.label.clone()]);
        rtl.state.log.clear();
    }
}

#[test]
fn the_direction_can_differ_inside_a_view_and_change_at_run_time() {
    let mut h = Harness::with_size(S::default(), 400.0, 200.0, |_: &S, _: &ViewCx| {
        column((
            row((press("a"), press("b"))),
            row((press("c"), row((press("d"), press("e"))).direction(LTR), press("f"))).direction(RTL),
            button("turn").on_press(|_: &mut S, cx: &mut Cx| cx.set_direction(RTL)),
        ))
        .items(Align::Stretch)
        .el()
    });
    h.settle();
    let x = |h: &Harness<S>, l: &str| h.get(l).rect.x;
    assert!(x(&h, "a") < x(&h, "b"));
    assert_eq!(h.get("c").rect.right(), 400.0);
    assert!(x(&h, "f") < x(&h, "d") && x(&h, "d") < x(&h, "e") && x(&h, "e") < x(&h, "c"));
    for l in ["c", "d", "e", "f"] {
        h.click_label(l);
    }
    assert_eq!(h.state.log, ["c", "d", "e", "f"]);
    h.click_label("turn");
    h.settle();
    assert_eq!(h.get("a").rect.right(), 400.0);
    assert!(x(&h, "d") < x(&h, "e"));
}

/// Draws a mark at its left edge and remembers what it hears.
struct Custom(Rc<RefCell<Vec<String>>>);
impl<S: 'static> View<S> for Custom {
    fn el(self) -> El<S> {
        El::new(self)
    }
}
impl<S: 'static> Widget<S> for Custom {
    type State = ();
    fn layout(&mut self, _: &mut (), _: &mut LayoutCx<S>, c: Constraints) -> Size {
        c.max
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let r = cx.bounds();
        cx.scene.fill(rect(r.x, r.y, 10.0, r.h), 0.0, Color::hex(0xFF0000));
        cx.scene.icon(icons::CHEVRON_RIGHT, rect(r.x + 40.0, r.y, 40.0, 40.0), 2.0, Color::hex(0x0000FF));
    }
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        match e {
            Event::PointerDown(p) => {
                self.0.borrow_mut().push(format!("{}", p.pos.x - cx.bounds().x));
                cx.focus();
            }
            Event::Wheel(w) => self.0.borrow_mut().push(format!("wheel {}", w.delta.x)),
            Event::KeyDown(k) => self.0.borrow_mut().push(format!("{:?} {:?}", k.key, cx.real_key(k).key)),
            _ => {}
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

#[test]
fn widgets_of_apps_need_not_know() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let log = heard.clone();
    let mut h = harness(200.0, 40.0, S::default(), move |_, _| Custom(log.clone()).el());
    let p = h.render();
    let at = |x: u32, y: u32| {
        let i = ((y * p.width + x) * 4) as usize;
        [p.data[i], p.data[i + 1], p.data[i + 2]]
    };
    assert_eq!(at(195, 20), [255, 0, 0]);
    assert_ne!(at(5, 20), [255, 0, 0]);
    // The icon is 40 to 80 from the right. The tip of the chevron points to the left.
    let blue = |x: u32, y: u32| at(x, y)[2] > 150 && at(x, y)[0] < 120;
    let (first, last) =
        (120..160).filter(|x| (0..40).any(|y| blue(*x, y))).fold((200, 0), |a, x| (a.0.min(x), a.1.max(x)));
    let mean = |x: u32| {
        let ys: Vec<_> = (0..40).filter(|y| blue(x, *y)).collect();
        ys.last().unwrap() - ys[0]
    };
    assert!(mean(first) < 8 && mean(last) > 15, "{first} to {last}");

    h.click(pt(170.0, 20.0));
    h.input(Input::Wheel { delta: pt(12.0, 0.0), precise: true, phase: WheelPhase::Moved });
    h.key(NamedKey::ArrowLeft);
    let left_is_right =
        format!("{:?} {:?}", Key::<&str>::Named(NamedKey::ArrowRight), Key::<&str>::Named(NamedKey::ArrowLeft));
    assert_eq!(*heard.borrow(), ["30", "wheel -12", &left_is_right]);
}

// ---- controls ----------------------------------------------------------------

#[test]
fn sliders_grow_to_the_left() {
    let mut h = harness(300.0, 100.0, S { range: (20.0, 70.0), ..S::default() }, |s, _| {
        let price = range_slider(0.0..=100.0, bind!(s.range)).label("price");
        column((slider(0.0..=100.0, bind!(s.value)).step(1.0).label("v"), price)).items(Align::Stretch).el()
    });
    let r = h.get("v").rect;
    h.click(pt(r.x + r.w * 0.25, r.center().y));
    assert!((h.state.value - 75.0).abs() < 4.0, "{}", h.state.value);
    h.drag(pt(r.x + r.w * 0.25, r.center().y), pt(r.right() - 1.0, r.center().y));
    assert_eq!(h.state.value, 0.0);
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowUp);
    assert_eq!(h.state.value, 2.0);
    // The lower end is the one at the right.
    let mut ends: Vec<_> = h.nodes().into_iter().filter(|n| n.role == Role::Slider && n.label != "v").collect();
    ends.sort_by(|a, b| a.rect.center().x.total_cmp(&b.rect.center().x));
    let right = ends.last().unwrap().rect.center();
    h.drag(right, right - pt(20.0, 0.0));
    assert!(h.state.range.0 > 22.0 && h.state.range.1 == 70.0, "{:?}", h.state.range);
}

#[test]
fn charts_run_from_right_to_left() {
    let mut h = harness(400.0, 200.0, S::default(), |_, _| {
        bar_chart([("first", [1.0, 5.0]), ("last", [5.0, 1.0])]).series(["x", "y"]).label("chart").el()
    });
    assert!(h.get("first").rect.x > h.get("last").rect.x);
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::ArrowLeft);
    assert_eq!(h.get("chart").value.as_deref(), Some("last: x 5, y 1"), "onwards is to the left");
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.get("chart").value.as_deref(), Some("first: x 1, y 5"));
    let p = center(&h, "last");
    h.move_to(p);
    h.settle();
    let panel = h.drawn().into_iter().find(|d| d.kind == "shadow").unwrap().rect;
    assert!(panel.x >= 0.0 && panel.right() < center(&h, "last").x, "beside the bars it is about: {panel:?}");
}

#[test]
fn arrow_keys_follow_what_is_seen() {
    let mut h = harness(600.0, 500.0, S { date: Date::new(2027, 3, 10).unwrap(), ..S::default() }, |s, _| {
        column((
            segmented([(0, "s0"), (1, "s1"), (2, "s2")], bind!(s.choice)).label("Segments"),
            tab_bar([0, 1, 2].map(|i| tab(i, icons::STAR, format!("t{i}"))), bind!(s.tab)),
            calendar(bind!(s.date)),
        ))
        .el()
    });
    let x = |h: &Harness<S>, l: &str| h.get(l).rect.x;
    assert!(x(&h, "s0") > x(&h, "s1") && x(&h, "t0") > x(&h, "t1"));
    h.click_label("s0");
    h.key(NamedKey::ArrowLeft);
    assert_eq!(h.state.choice, 1);
    h.key(NamedKey::ArrowRight);
    assert_eq!(h.state.choice, 0);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused().unwrap().label, "t0");
    h.key(NamedKey::ArrowLeft);
    assert_eq!(h.state.tab, 1);
    let day = h.nodes().into_iter().find(|n| n.label.contains("10") && n.label.contains("March")).unwrap();
    h.click(day.rect.center());
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::Enter);
    assert_eq!(h.state.date, Date::new(2027, 3, 11).unwrap());
}

#[test]
fn trees_open_to_the_left() {
    let mut h = harness(300.0, 300.0, S::default(), |s, _| {
        outline(
            [1, 2],
            |_: &S, n| if *n < 1000 { (1..4).map(|d| n * 10 + d).collect() } else { vec![] },
            |_: &S, n| text(format!("n{n}")),
        )
        .expanded(bind!(s.open))
        .selection(bind!(s.picked))
        .el()
    });
    assert!(center(&h, "Expand").x > 260.0, "the triangle leads");
    h.click_label("n1");
    h.key(NamedKey::ArrowLeft);
    assert!(h.state.open.contains(&1));
    h.key(NamedKey::ArrowLeft);
    assert_eq!(h.state.picked, Some(11));
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowRight);
    assert!(h.state.open.is_empty());
}

#[test]
fn rows_are_swiped_to_the_right() {
    let s = S { items: (0..20).collect(), ..S::default() };
    let mut h = harness(300.0, 300.0, s, |s, _| {
        lazy_list(s.items.len(), |s: &S, i| text(format!("item {}", s.items[i])).height(30.0).el())
            .swipe_actions(|s: &S, i| {
                let id = s.items[i];
                vec![
                    swipe_action(icons::TRASH, "Delete").on_press(move |s: &mut S, _| s.items.retain(|x| *x != id)),
                    swipe_action(icons::FLAG, "Flag").on_press(add("flag")),
                ]
            })
            .el()
    });
    let y = center(&h, "item 2").y;
    h.swipe(pt(150.0, y), pt(250.0, y), 0.4);
    h.settle();
    assert!(h.get("item 2").rect.right() > 300.0, "it stays open");
    h.click(pt(110.0, y));
    assert_eq!(h.state.log, ["flag"]);
    h.settle();
    h.swipe(pt(10.0, y), pt(260.0, y), 0.3);
    h.settle();
    assert!(!h.state.items.contains(&2));
}

// ---- menus and shortcuts -----------------------------------------------------

#[test]
fn menus_line_up_at_the_right_and_submenus_open_to_the_left() {
    let mut h = harness(600.0, 400.0, S::default(), |_, _| {
        let share = menu([menu_item("Mail").on_select(add("mail")), menu_item("Link").on_select(add("link"))]);
        let all = menu([
            menu_item("New").on_select(add("new")),
            menu_item("Share").submenu(share),
            menu_item("Back").shortcut("alt+left").on_select(add("back")),
        ]);
        menu_button("File", all).position_in(Align::Center, Align::Start)
    });
    let button = h.get("File").rect;
    h.click_label("File");
    h.settle();
    let share = h.get("Share").rect;
    assert!((share.right() - button.right()).abs() < 12.0 && share.x < button.x, "{share:?} {button:?}");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::ArrowLeft);
    h.settle();
    let mail = h.get("Mail").rect;
    assert!(mail.right() <= share.x + 12.0, "{mail:?} {share:?}");
    assert_eq!(h.focused().unwrap().label, "Mail");
    h.key(NamedKey::ArrowRight);
    h.settle();
    assert!(!h.exists("Mail") && h.exists("Share"));
    h.click_label("Share");
    h.settle();
    h.click_label("Link");
    assert_eq!(h.state.log, ["link"]);
    // Shortcuts mean the key that is printed there.
    h.click_label("File");
    h.shortcut("alt+right");
    assert_eq!(h.state.log, ["link"]);
    h.shortcut("alt+left");
    assert_eq!(h.state.log, ["link", "back"]);
}

#[test]
fn shortcuts_mean_the_key_that_is_pressed() {
    let mut h = harness(300.0, 200.0, S::default(), |_, _| {
        text("x").el().shortcut("alt+left", add("left")).shortcut("alt+right", add("right"))
    });
    h.shortcut("alt+left");
    h.shortcut("alt+right");
    assert_eq!(h.state.log, ["left", "right"]);
}

// ---- navigation and windows --------------------------------------------------

fn stack(s: &S, _: &ViewCx) -> El<S> {
    navigation_stack(bind!(s.path), scroll_page("Home", press("home")), |n| {
        let bar = toolbar(format!("Page {n}")).trailing(icon_button(icons::STAR, "Star").on_press(add("star")));
        scroll_page(bar, text(format!("on {n}")))
    })
    .el()
}

#[test]
fn pages_come_from_the_left_and_go_back_from_the_right_edge() {
    let mut h = harness(400.0, 500.0, S::default(), stack);
    h.state.path = vec![1];
    h.resize(400.0, 501.0);
    h.run(0.1);
    let x = h.get("on 1").rect.right();
    assert!(x > 0.0 && x < 370.0, "on its way from the left: {x}");
    h.settle();
    assert_eq!(h.get("on 1").rect.right(), 380.0);
    assert!(center(&h, "Back").x > 340.0 && center(&h, "Star").x < 60.0);
    // From the left edge nothing happens, from the right one the page follows the finger.
    h.swipe(pt(5.0, 250.0), pt(150.0, 250.0), 0.1);
    h.settle();
    assert_eq!(h.state.path, [1]);
    h.swipe(pt(395.0, 250.0), pt(250.0, 250.0), 0.1);
    assert!(h.state.path.is_empty());
    h.settle();
    h.state.path = vec![1, 2];
    h.resize(400.0, 500.0);
    h.settle();
    h.shortcut("alt+left");
    assert_eq!(h.state.path, [1, 2]);
    h.shortcut("alt+right");
    assert_eq!(h.state.path, [1]);
}

#[test]
fn the_sidebar_is_at_the_right() {
    let s = S { side: true, width: 240.0, ..S::default() };
    let mut h = harness(1000.0, 600.0, s, |s, _| {
        split_view(press("in sidebar"), press("main"))
            .shown(bind!(s.side))
            .width(bind!(s.width))
            .limits(180.0, 320.0)
            .el()
    });
    assert!(center(&h, "in sidebar").x > 752.0 && center(&h, "main").x < 752.0);
    h.drag(pt(752.0, 300.0), pt(722.0, 300.0));
    assert_eq!(h.state.width, 270.0);
}

#[test]
#[cfg(not(target_os = "macos"))]
fn the_window_itself_is_not_mirrored() {
    let view = |_: &S, _: &ViewCx| window_frame(scroll_page(toolbar("Title").window_bar(), text("x"))).el();
    let mut h = harness(600.0, 400.0, S::default(), view);
    let mut ltr = Harness::with_size(S::default(), 600.0, 400.0, view);
    ltr.settle();
    for l in ["Minimize", "Maximize", "Close"] {
        assert_eq!(h.get(l).rect, ltr.get(l).rect);
    }
    let mut grab = |x, y| {
        h.commands.clear();
        h.move_to(pt(x, y));
        h.press();
        h.release();
        h.commands.pop()
    };
    assert_eq!(grab(1.0, 200.0), Some(Command::ResizeWindow(Some(Edge::Left), None)));
    assert_eq!(grab(598.0, 2.0), Some(Command::ResizeWindow(Some(Edge::Right), Some(Edge::Top))));
}

// ---- text --------------------------------------------------------------------

const HEBREW: &str = "שלום עולם";

#[test]
fn fields_start_at_the_right_and_arrow_keys_move_as_seen() {
    let mut h = harness(300.0, 100.0, S::default(), |s, _| {
        text_field(bind!(s.text)).label("field").placeholder("חיפוש").width(300.0).el()
    });
    let r = h.get("field").rect;
    h.click_label("field");
    let start = caret(&mut h);
    assert!(start.x > r.right() - 30.0, "{start:?}");
    h.type_text(HEBREW);
    let end = caret(&mut h);
    assert!(end.x < start.x - 40.0 && end.x > r.x + 30.0, "{end:?}");
    h.key(NamedKey::ArrowRight);
    assert!(caret(&mut h).x > end.x, "towards the start");
    h.key(NamedKey::ArrowLeft);
    assert_eq!(caret(&mut h), end);
    h.key(NamedKey::Home);
    assert_eq!(caret(&mut h), start);
    // A click puts the caret where it is seen.
    h.click(pt(end.x + 1.0, r.center().y));
    h.settle();
    h.type_text("!");
    assert_eq!(h.state.text, format!("{HEBREW}!"));
    h.double_click(pt(start.x - 8.0, r.center().y));
    h.shortcut("cmd+c");
    assert_eq!(h.clipboard().unwrap(), "שלום");
}

#[test]
fn lines_in_editors_start_where_their_language_does() {
    let s = S { text: format!("{HEBREW}\nEnglish"), ..S::default() };
    let mut h = harness(400.0, 200.0, s, |s, _| text_editor(bind!(s.text)).label("editor").width(400.0).el());
    let r = h.get("editor").rect;
    h.click(pt(r.right() - 14.0, r.y + 18.0));
    h.key(NamedKey::Home);
    let hebrew = caret(&mut h);
    assert!(hebrew.x > r.right() - 30.0, "{hebrew:?}");
    h.key(NamedKey::ArrowDown);
    h.key(NamedKey::Home);
    let english = caret(&mut h);
    assert!(english.x < r.x + 30.0 && english.y > hebrew.y, "{english:?}");
}

/// The names of an Arabic calendar.
fn arabic() -> DateLocale {
    let months =
        ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"];
    DateLocale {
        months: months.map(String::from),
        short_months: months.map(String::from),
        am: "ص".into(),
        pm: "م".into(),
        ..DateLocale::default()
    }
}

#[test]
fn clocks_read_from_left_to_right() {
    let time = Time::new(9, 41, 0).unwrap();
    let mut h = harness(300.0, 200.0, S { time, ..S::default() }, |s, _| {
        time_picker(bind!(s.time)).hour12(true).locale(arabic()).label("time").el()
    });
    // From the hour to the minute it is the right arrow, although the interface runs left.
    h.key(NamedKey::Tab);
    h.key(NamedKey::ArrowRight);
    h.key(NamedKey::ArrowUp);
    assert_eq!(h.state.time, Time::new(9, 42, 0).unwrap());
    h.key(NamedKey::ArrowLeft);
    h.key(NamedKey::ArrowUp);
    assert_eq!(h.state.time, Time::new(10, 42, 0).unwrap());
}

/// To be looked at: Arabic, Hebrew and Persian in most of what shows text.
#[test]
fn a_page_in_arabic_hebrew_and_persian() {
    let s = S {
        text: "مرحبا بالعالم 123 hello".into(),
        value: 30.0,
        date: Date::new(2027, 3, 18).unwrap(),
        time: Time::new(9, 41, 0).unwrap(),
        ..S::default()
    };
    let mut h = harness(420.0, 760.0, s, |s, cx| {
        let long = "النص العربي يُكتب من اليمين إلى اليسار، ويمكن أن يحتوي على أرقام مثل 2027 وكلمات مثل Rust في وسطه دون أي مشكلة.";
        let body = column((
            text(long),
            text("סדר המילים נכון גם כאשר יש English באמצע המשפט, ואפילו (סוגריים).").secondary(),
            text("متن فارسی با نویسه‌های پ، چ، ژ و گ").text_align(TextAlign::Center).align(Align::Stretch),
            row((button("إلغاء"), button("حفظ").prominent().icon(icons::CHECK), spacer(), badge("جديد"))).gap(8.0),
            toggle("الإشعارات", bind!(s.side)),
            text_field(bind!(s.text)).label("الاسم").icon(icons::USER),
            text_editor(bind!(s.text)).label("ملاحظات").min_lines(2),
            slider(0.0..=100.0, bind!(s.value)).label("الصوت"),
            section("عام", (list_row("الصور").icon_tile(icons::IMAGE, cx.theme.colors.pink).detail("48 GB").chevron(),), ()),
            row((
                date_picker(bind!(s.date)).locale(arabic()).label("التاريخ"),
                time_picker(bind!(s.time)).locale(arabic()).hour12(true).label("الوقت"),
            ))
            .gap(8.0),
            segmented([(0, "يوم"), (1, "أسبوع"), (2, "شهر")], bind!(s.choice)).label("المدة"),
        ));
        let back = icon_button(icons::ARROW_LEFT, "رجوع");
        scroll_page(toolbar("الإعدادات").leading(back), body.gap(14.0).items(Align::Stretch)).el()
    })
    .scale(2.0);
    h.settle();
    h.screenshot("right-to-left");
    let r = h.get("الإعدادات").rect;
    assert!(r.right() > 380.0, "{r:?}");
}

// ---- a whole app -------------------------------------------------------------

#[test]
fn the_mail_example_is_mirrored() {
    for (size, w, h) in [("wide", 1160.0, 760.0), ("narrow", 390.0, 780.0)] {
        let open = |direction| {
            let mut h = Harness::with_size(mail::Mail::default(), w, h, mail::view).scale(2.0);
            h.settings(Settings { direction: Some(direction), ..Default::default() });
            h.settle();
            h
        };
        let (mut ltr, mut rtl) = (open(LTR), open(RTL));
        let mut check = |name: &str, act: &dyn Fn(&mut Harness<mail::Mail>)| {
            for h in [&mut ltr, &mut rtl] {
                act(h);
                h.settle();
            }
            rtl.screenshot(&format!("mail-{name}-{size}-rtl"));
            // What the buttons of the window displace is not the mirror image.
            let same = ["Minimize", "Maximize", "Close", "Sidebar", "Back", "New message"];
            let own = |n: &Found| n.role != Role::Window && !same.contains(&n.label.as_str()) && n.rect.y > 90.0;
            let find = |h: &Harness<mail::Mail>| -> Vec<_> { h.nodes().into_iter().filter(own).collect() };
            let (l, r) = (find(&ltr), find(&rtl));
            let sidebar = ltr.find("Mailboxes").map_or(0.0, |_| 250.0);
            for r in r.iter().filter(|r| r.rect.x < w - sidebar) {
                let near = |l: &&Found| {
                    let want = l.rect.mirrored(w);
                    l.label == r.label && (want.x - r.rect.x).abs() < 1.01 && (want.y - r.rect.y).abs() < 1.01
                };
                assert!(l.iter().any(|l| near(&l)), "{name} {size}: {:?} {:?} at {:?}", r.role, r.label, r.rect);
            }
        };
        check("message", &|_| {});
        if size == "narrow" {
            check("list", &|h| h.click_label("Back"));
        } else {
            check("menu", &|h| {
                let row = h.nodes().into_iter().find(|n| n.label.contains("Library")).unwrap().rect;
                h.right_click(row.center());
            });
            check("closed", &|h| h.key(NamedKey::Escape));
        }
        check("compose", &|h| h.shortcut("cmd+n"));
        check("wrong", &|h| h.shortcut("cmd+enter"));
    }
}

#[test]
fn fingers_select_text_where_it_is_drawn() {
    let s = S { text: "שלום עולם one two".into(), ..S::default() };
    let mut h = harness(500.0, 300.0, s, |s, _| {
        column((
            text_field(bind!(s.text)).label("field"),
            text("مرحبا بالعالم، هذا نص طويل يحتاج إلى أكثر من سطر واحد").selectable().width(200.0),
        ))
        .gap(90.0)
        .padding(Insets { left: 40.0, top: 60.0, right: 200.0, bottom: 20.0 })
    });
    h.set_appearance(Appearance::Dark);
    for name in ["field", "text"] {
        let r = match name {
            "field" => h.get("field").rect,
            _ => h.nodes().into_iter().find(|n| n.value.as_deref().is_some_and(|v| v.starts_with("مر"))).unwrap().rect,
        };
        // Padding is swapped, so the space is at the left.
        assert!((r.right() - 460.0).abs() < 1.0, "{name}: {r:?}");
        let p = pt(r.right() - 24.0, r.y + 12.0);
        h.run(1.0);
        h.input(Input::Touch { id: 1, phase: TouchPhase::Down, pos: p });
        h.run(0.7);
        h.input(Input::Touch { id: 1, phase: TouchPhase::Up, pos: p });
        h.settle();
        h.screenshot(&format!("right-to-left-touch-{name}"));
        // The menu is by the finger and leaves the word free.
        let copy = h.get("Copy").rect;
        assert!((copy.center().x - p.x).abs() < 160.0, "{name}: {copy:?} for {p:?}");
        assert!(!copy.expand(4.0).contains(p), "{name}: {copy:?} for {p:?}");
        h.click_label("Copy");
        let word = h.clipboard().unwrap();
        assert_eq!(word, if name == "field" { "שלום" } else { "مرحبا" });
    }
}

#[test]
fn the_buttons_of_the_window_are_only_in_its_corner() {
    let mut h = harness(900.0, 400.0, S::default(), |_, _| {
        let bar = toolbar("Page").window_bar().leading(button("In bar"));
        split_view(text("Sidebar"), scroll_page(bar, text("Content"))).el()
    });
    let drawn = |h: &Harness<S>| format!("{:?}", h.drawn());
    let before = drawn(&h);
    // The view is built again and drawn once.
    h.update(|_| {});
    assert_eq!(drawn(&h), before);
}
