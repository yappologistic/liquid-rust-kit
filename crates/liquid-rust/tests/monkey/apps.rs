//! Interfaces that combine many components the way real apps do, for being used at random.

use liquid_rust::*;
use std::collections::HashSet;

use crate::monkey::Rng;

// ---- file manager --------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: u32,
    pub name: String,
    pub size: f64,
}
#[derive(Clone, Debug)]
pub struct Manager {
    pub entries: Vec<Entry>,
    pub selected: HashSet<u32>,
    pub sort: Option<TableSort>,
    pub order: Vec<usize>,
    pub columns: usize,
    pub open: HashSet<u32>,
    pub folder: Option<u32>,
    pub sidebar: bool,
    pub widths: (f32, f32),
    pub inspector: bool,
    pub renaming: Option<u32>,
    pub draft: String,
    pub info: Option<u32>,
    pub query: String,
    pub locked: bool,
    pub stubborn: bool,
}
impl Default for Manager {
    fn default() -> Self {
        let entry =
            |id: u32| Entry { id, name: format!("{} {id}", ["Ant", "bee", "Cat"][id as usize % 3]), size: id as f64 };
        Manager {
            entries: (0..90).map(entry).collect(),
            selected: HashSet::new(),
            sort: None,
            order: Vec::new(),
            columns: 5,
            open: HashSet::from([1]),
            folder: None,
            sidebar: true,
            widths: (240.0, 260.0),
            inspector: true,
            renaming: None,
            draft: String::new(),
            info: None,
            query: String::new(),
            locked: false,
            stubborn: false,
        }
    }
}
impl Manager {
    fn shown(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        (0..self.entries.len()).filter(|i| self.entries[*i].name.to_lowercase().contains(&q)).collect()
    }
    fn sort(&mut self) {
        let Some(TableSort { column, descending }) = self.sort else { return };
        self.entries.sort_by(|a, b| {
            let o = if column == 0 { a.name.cmp(&b.name) } else { a.size.total_cmp(&b.size) };
            if descending { o.reverse() } else { o }
        });
    }
    fn delete(&mut self) {
        self.entries.retain(|e| !self.selected.contains(&e.id));
    }
}
pub fn manager(app: &Manager, _: &ViewCx) -> El<Manager> {
    let shown = std::rc::Rc::new(app.shown());
    let n = shown.len();
    let at = shown.clone();
    let name = table_column("Name", move |app: &Manager, i| {
        let e = &app.entries[at[i]];
        if app.renaming == Some(e.id) {
            let id = e.id;
            text_field(bind!(app.draft))
                .label("New name")
                .on_submit(move |app: &mut Manager, _| {
                    let name = std::mem::take(&mut app.draft);
                    app.entries.iter_mut().filter(|e| e.id == id).for_each(|e| e.name = name.clone());
                    app.renaming = None;
                })
                .key("rename")
        } else {
            row((icon(icons::FILE), text(&e.name).single_line())).el()
        }
    });
    let mut columns = vec![name.flex(2.0).min_width(120.0).sortable()];
    for c in 1..app.columns {
        let at = shown.clone();
        let cell = move |app: &Manager, i: usize| text(format!("{:.1}", app.entries[at[i]].size * c as f64));
        let column = table_column(format!("Column {c}"), cell).align(Align::End);
        let column = if c % 3 == 0 { column.fixed() } else { column.sortable() };
        columns.push(if c % 2 == 0 { column.width(90.0) } else { column.min_width(70.0) });
    }
    let (key, for_menu, by_name) = (shown.clone(), shown.clone(), shown);
    let stubborn = app.stubborn;
    let order = Binding::new(app.order.clone(), move |app: &mut Manager, o, _| {
        if !stubborn {
            app.order = o;
        }
    });
    let files = table(columns, n)
        .label("Files")
        .sort(bind!(app.sort).and_then(|app, _| app.sort()))
        .order(order)
        .selection_by_key(move |app: &Manager, i| app.entries[key[i]].id, bind!(app.selected))
        .on_activate(|app, i, _| app.info = app.shown().get(i).map(|i| app.entries[*i].id))
        .row_menu(move |app, i| {
            let id = app.entries[for_menu[i]].id;
            menu([
                menu_item("Rename").on_select(move |app: &mut Manager, cx| {
                    app.renaming = Some(id);
                    app.draft = app.entries.iter().find(|e| e.id == id).map_or(String::new(), |e| e.name.clone());
                    cx.focus("rename");
                }),
                menu_item("Move to").submenu(menu([
                    menu_item("Trash").destructive().on_select(|app: &mut Manager, _| app.delete()),
                    menu_item("Nowhere").disabled(true),
                ])),
            ])
        })
        .rows(move |l| {
            l.on_delete(|app: &mut Manager, _| app.delete())
                .type_to_select(move |app, i| app.entries[by_name[i]].name.clone())
        });
    let info = app.info.and_then(|id| app.entries.iter().find(|e| e.id == id)).cloned();
    let page = fixed_page(
        toolbar("Files").trailing(toolbar_group((
            toolbar_button(icons::TRASH, "Delete").on_press(|app: &mut Manager, _| app.delete()),
            toolbar_button(icons::INFO, "Inspector").on_press(|app: &mut Manager, _| app.inspector ^= true),
            menu_button(toolbar_button(icons::ELLIPSIS, "Options"), {
                menu([
                    menu_item("Locked").checked(app.locked).on_select(|app: &mut Manager, _| app.locked ^= true),
                    menu_item("Fewer columns")
                        .keep_open()
                        .on_select(|app: &mut Manager, _| app.columns = (app.columns - 1).max(1)),
                ])
            }),
        ))),
        files.disabled(app.locked),
    )
    .pinned(search_field(bind!(app.query)))
    .sheet_for(
        info,
        |app: &mut Manager, _| app.info = None,
        |e: Entry| {
            let id = e.id;
            let size = Binding::new(e.size as f32, move |app: &mut Manager, v: f32, _| {
                app.entries.iter_mut().filter(|e| e.id == id).for_each(|e| e.size = v as f64);
            });
            column((
                text(e.name).title2(),
                slider(0.0..=100.0, size).label("Size"),
                text_field(bind!(app.draft)).label("Note"),
            ))
            .items(Align::Stretch)
            .el()
        },
    );
    let tree = outline(
        [1u32, 2, 3],
        |_: &Manager, i| (i * 10..i * 10 + 5).filter(|_| *i < 200).collect::<Vec<_>>(),
        |_: &Manager, i| text(format!("Folder {i}")).single_line(),
    );
    let tree = tree.expanded(bind!(app.open)).selection(bind!(app.folder)).type_to_select(|_, i| i.to_string());
    let chosen = app.entries.iter().find(|e| app.selected.contains(&e.id));
    let inspector = scroll(
        column((
            text(chosen.map_or("Nothing selected".into(), |e| e.name.clone())).headline(),
            chosen.map(|e| progress_bar((e.size / 90.0) as f32).label("Share")),
            disclosure("More", true, text("Details that go on for a while and wrap onto several lines.")),
            donut_chart([("Used", app.entries.len() as f32), ("Free", 90.0 - app.entries.len() as f32)]),
        ))
        .padding(12.0),
    );
    split_view(tree, page)
        .shown(bind!(app.sidebar))
        .width(bind!(app.widths.0))
        .inspector(inspector, bind!(app.inspector))
        .inspector_width(bind!(app.widths.1))
        .el()
}
pub fn shake_manager(r: &mut Rng, app: &mut Manager) {
    match r.below(12) {
        0 => app.entries.clear(),
        1 => app.entries = Manager::default().entries,
        2 => app.columns = 1 + r.below(7),
        3 => app.locked ^= true,
        4 => app.stubborn ^= true,
        5 if !app.entries.is_empty() => {
            let i = r.below(app.entries.len());
            app.entries.remove(i);
        }
        6 => app.entries.reverse(),
        10 => app.sidebar ^= true,
        11 => app.inspector ^= true,
        7 => app.order = vec![r.below(9), 77, r.below(9), r.below(9)],
        8 => {
            let odd = r.pick(&[f64::NAN, f64::INFINITY, -1.0e30, 1.0e38, 0.0]);
            app.entries.iter_mut().take(5).for_each(|e| e.size = odd);
            app.entries.iter_mut().skip(5).take(3).for_each(|e| e.name.clear());
        }
        _ => app.query = r.pick(&["", "a", "zzz"]).into(),
    }
}

// ---- conversation --------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Message {
    id: u64,
    from: u64,
    text: String,
    /// The height of its picture once that is loaded.
    picture: Option<f32>,
}
#[derive(Clone, Debug)]
pub struct Chat {
    messages: Vec<Message>,
    unread_from: u64,
    draft: String,
    who: usize,
    shown: bool,
    width: f32,
    details: bool,
    reply: Option<u64>,
    loading: bool,
    asking: bool,
}
impl Default for Chat {
    fn default() -> Self {
        let message = |id: u64| Message {
            id,
            from: id / 3 % 2,
            text: "words ".repeat(1 + (id * 7 % 23) as usize),
            picture: id.is_multiple_of(6).then_some(0.0),
        };
        Chat {
            messages: (1000..1060).map(message).collect(),
            unread_from: 1052,
            draft: String::new(),
            who: 0,
            shown: true,
            width: 230.0,
            details: false,
            reply: None,
            loading: false,
            asking: false,
        }
    }
}
impl Chat {
    fn send(&mut self) {
        let id = self.messages.last().map_or(5000, |m| m.id + 1);
        let text = std::mem::take(&mut self.draft);
        self.messages.push(Message { id, from: 0, text, picture: None });
        self.reply = None;
    }
}
pub fn chat(app: &Chat, cx: &ViewCx) -> El<Chat> {
    let (blue, plain) = (cx.theme.colors.blue, cx.theme.colors.surface);
    let list = lazy_list(app.messages.len(), move |app: &Chat, i| {
        let m = &app.messages[i];
        let id = m.id;
        let picture = m.picture.map(|h| {
            ().size(180.0, h).background(blue, 12.0).access_label("Picture").on_tap(move |app: &mut Chat, _| {
                app.messages.iter_mut().filter(|m| m.id == id).for_each(|m| m.picture = Some(90.0))
            })
        });
        let bubble = column((text(&m.text).selectable(), picture)).gap(6.0).padding((8.0, 12.0));
        let side = if m.from == 0 { Align::End } else { Align::Start };
        let c = if m.from == 0 { blue.alpha(0.3) } else { plain };
        bubble.background(c, 16.0).max_width(300.0).padding((3.0, 12.0)).position_in(side, Align::Start)
    })
    .label("Messages")
    .row_key(|app: &Chat, i| app.messages[i].id)
    .section_title(|app, i| if app.messages[i].id < app.unread_from { "Earlier" } else { "Unread" }.into())
    .starts_at_end()
    .on_start_reached(|app, cx| {
        if !app.loading && app.messages.first().is_some_and(|m| m.id > 900) {
            app.loading = true;
            cx.after(0.3, |app: &mut Chat, _| {
                app.loading = false;
                let first = app.messages.first().map_or(900, |m| m.id);
                let older = Chat::default().messages.into_iter().take(10);
                app.messages.splice(0..0, older.map(|m| Message { id: m.id + first - 1010, ..m }));
            });
        }
    })
    .swipe_actions(|app, i| {
        let id = app.messages[i].id;
        let remove = move |app: &mut Chat, _: &mut Cx| app.messages.retain(|m| m.id != id);
        vec![
            swipe_action(icons::REPLY, "Reply").on_press(move |app: &mut Chat, _| app.reply = Some(id)),
            swipe_action(icons::TRASH, "Delete").destructive().on_press(remove),
        ]
    });
    let reply = app.reply.and_then(|id| app.messages.iter().find(|m| m.id == id));
    let reply = reply.map(|m| {
        let cancel = icon_button(icons::X, "Cancel reply").on_press(|app: &mut Chat, _| app.reply = None);
        row((text(&m.text).caption().single_line().flex(1.0), cancel))
    });
    let composer = column((
        reply,
        row((
            text_editor(bind!(app.draft)).label("Message").min_lines(1).max_lines(5).flex(1.0),
            icon_button(icons::SEND, "Send").on_press(|app: &mut Chat, _| app.send()).disabled(app.draft.is_empty()),
        )),
    ))
    .items(Align::Stretch)
    .padding(8.0);
    let people = ["Ada", "Bob", ""].into_iter().enumerate();
    let people = sidebar_section("People", people.map(|(i, p)| sidebar_item(i, p).icon(icons::USER).badge(i as i32)));
    let title = toolbar(["Ada", "Bob", ""][app.who])
        .trailing(toolbar_button(icons::INFO, "Details").on_press(|app: &mut Chat, _| app.details = true));
    let talk = column((list_page(title, list).flex(1.0), composer)).gap(0.0).items(Align::Stretch);
    let clear = |app: &mut Chat, _: &mut Cx| (app.messages.clear(), app.details = false).0;
    split_view(sidebar([people], bind!(app.who)), talk)
        .shown(bind!(app.shown))
        .width(bind!(app.width))
        .sheet(
            app.details,
            |app: &mut Chat, _| app.details = false,
            move || {
                sheet(
                    column((
                        text("Details").title2(),
                        button("Clear").destructive().on_press(|app: &mut Chat, _| app.asking = true).alert(
                            app.asking,
                            |app: &mut Chat, _| app.asking = false,
                            || dialog("Clear all?").destructive_action("Clear all", clear).cancel("Keep"),
                        ),
                        lazy_list(app.messages.len().min(40), |app: &Chat, i| {
                            list_row(app.messages.get(i).map_or("", |m| &m.text)).single_line()
                        })
                        .height(200.0),
                    ))
                    .items(Align::Stretch),
                )
                .detents([0.4, 0.9])
            },
        )
        .el()
}
pub fn shake_chat(r: &mut Rng, app: &mut Chat) {
    match r.below(9) {
        0 => app.messages.clear(),
        1 | 2 => app.messages.iter_mut().filter_map(|m| m.picture.as_mut()).for_each(|h| *h = 120.0 - *h),
        3 | 4 => {
            let id = app.messages.last().map_or(5000, |m| m.id + 1);
            app.messages.push(Message { id, from: 1, text: "Fresh news".into(), picture: None });
        }
        5 => {
            app.messages.pop();
        }
        6 if !app.messages.is_empty() => {
            let i = r.below(app.messages.len());
            app.messages.remove(i);
        }
        7 => app.unread_from = app.messages.last().map_or(0, |m| m.id + 1).saturating_sub(r.below(12) as u64),
        _ => app.details ^= true,
    }
}

// ---- settings ------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Preferences {
    path: Vec<usize>,
    query: String,
    on: bool,
    level: f32,
    span: (f32, f32),
    count: i32,
    choice: usize,
    choices: usize,
    name: String,
    color: Color,
    day: Option<Date>,
    time: Time,
    popover: bool,
    more: bool,
    stubborn: bool,
    locked: bool,
    wheel: usize,
}
impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            path: Vec::new(),
            query: String::new(),
            on: true,
            level: 0.4,
            span: (0.2, 0.7),
            count: 3,
            choice: 1,
            choices: 4,
            name: "Ada".into(),
            color: Color::hex(0x3478F6),
            day: Date::new(2027, 3, 18),
            time: Time::new(9, 41, 0).unwrap(),
            popover: false,
            more: false,
            stubborn: false,
            locked: false,
            wheel: 2,
        }
    }
}
pub fn preferences(app: &Preferences, _: &ViewCx) -> El<Preferences> {
    let options = |n: usize| (0..n).map(|i| (i, format!("Option {i}")));
    let stubborn = app.stubborn;
    let on = move |b: bool| {
        Binding::new(b, move |app: &mut Preferences, v, _| {
            if !stubborn {
                app.on = v;
            }
        })
    };
    let words = ["Network", "Sound", "Display", "Keyboard", "Privacy", "Storage", "About"];
    let page = |title: &'static str, depth: usize| {
        let found = words.iter().enumerate().filter(|(_, w)| w.to_lowercase().contains(&app.query.to_lowercase()));
        let links = found.map(|(i, w)| {
            let go = move |app: &mut Preferences, _: &mut Cx| app.path.push(i);
            list_row(*w).icon_tile(icons::SETTINGS, Color::hex(0x888888)).chevron().on_press(go)
        });
        let popover = button("Options").on_press(|app: &mut Preferences, _| app.popover = true).popover(
            app.popover && depth == app.path.len(),
            |app: &mut Preferences, _| app.popover = false,
            || {
                let more = menu([
                    menu_item("Reset").on_select(|app: &mut Preferences, _| *app = Preferences::default()),
                    menu_item("Deeper")
                        .submenu(menu([menu_item("Close").on_select(|app: &mut Preferences, _| app.popover = false)])),
                ]);
                column((
                    picker(options(app.choices), bind!(app.choice)).label("Choice"),
                    menu_button("More", more),
                    date_picker(bind!(app.day)).label("Day"),
                    color_well(bind!(app.color)).label("Colour"),
                ))
                .width(220.0)
            },
        );
        // An app that wants steps of a tenth.
        let level = Binding::new(app.level, |app: &mut Preferences, v: f32, _| app.level = (v * 10.0).round() / 10.0);
        let rows = (
            toggle("On", on(app.on)),
            form_row("Level", slider(0.0..=1.0, level).label("Level")),
            form_row("Span", range_slider(0.0..=1.0, bind!(app.span)).label("Span")),
            form_row("Count", stepper(0..=9, bind!(app.count)).label("Count")),
            form_row("Name", text_field(bind!(app.name)).label("Name").max_length(12)),
            form_row("Time", time_picker(bind!(app.time)).label("Time")),
            form_row("Choice", segmented(options(app.choices), bind!(app.choice)).label("Segments")),
        );
        let wheel = wheel_picker((0..app.choices).map(|i| i.to_string()), bind!(app.wheel)).label("Wheel").looping();
        let more =
            disclosure("More", bind!(app.more), column((wheel, radio_group(options(app.choices), bind!(app.choice)))));
        let content = form((
            section("Pages", links, ()),
            section("Values", rows, "All of them."),
            section((), (more, popover), ()),
        ));
        fixed_page(title, content.disabled(app.locked)).pinned(search_field(bind!(app.query)))
    };
    navigation_stack(bind!(app.path), page("Settings", 0), |i| page(words[*i % words.len()], *i + 1)).el()
}
pub fn shake_preferences(r: &mut Rng, app: &mut Preferences) {
    let odd = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0e30, 1.0e38, -0.0, 7.0];
    match r.below(12) {
        0 => app.path.clear(),
        1 => app.path = (0..r.below(5)).map(|_| r.below(7)).collect(),
        2 => app.level = r.pick(&odd),
        3 => app.span = (r.pick(&odd), r.pick(&odd)),
        4 => app.count = r.pick(&[i32::MIN, i32::MAX, -1, 5]),
        5 => app.choices = r.below(6),
        6 => app.stubborn ^= true,
        7 => app.locked ^= true,
        8 => app.popover ^= true,
        9 => app.query = r.pick(&["", "s", "zz"]).into(),
        10 => app.name = r.pick(&["", "\n\n", "A name that is much too long for it", "שלום"]).into(),
        _ => (app.day, app.wheel) = (None, r.below(9)),
    }
}

// ---- dashboard -----------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Dashboard {
    values: Vec<f32>,
    tab: usize,
    range: usize,
    cards: usize,
    refreshing: bool,
    hidden: HashSet<usize>,
}
impl Default for Dashboard {
    fn default() -> Self {
        let values = vec![3.0, 7.0, 2.0, 9.0, 4.0, 6.0, 5.0];
        Dashboard { values, tab: 0, range: 1, cards: 12, refreshing: false, hidden: HashSet::new() }
    }
}
pub fn dashboard(app: &Dashboard, cx: &ViewCx) -> El<Dashboard> {
    let v = &app.values;
    let points = || v.iter().enumerate().map(|(i, v)| (format!("Day {i}"), *v));
    let both = || v.iter().enumerate().map(|(i, v)| (format!("{i}"), [*v, v * 0.5]));
    let first = v.first().copied().unwrap_or(0.0);
    let body = |i: usize| -> El<Dashboard> {
        match i % 8 {
            0 => bar_chart(points()).label("Bars").height(120.0),
            1 => line_chart(both()).series(["One", "Two"]).area().label("Lines").height(90.0 + 10.0 * i as f32),
            2 => donut_chart(points()).height(130.0),
            3 => gauge(first, 0.0..=10.0).label("Gauge").el(),
            4 => bar_chart(both()).series(["One", "Two"]).stacked().label("Stacked").height(140.0),
            5 => row((sparkline(v.clone()).label("Spark"), progress_ring(first / 10.0).label("Ring"))).el(),
            6 => goal_rings([goal("Move", first / 5.0, cx.theme.colors.red)]).el(),
            _ => scroll(row((0..9).map(|i| chip(format!("Chip {i}")))).padding(4.0)).horizontal().el(),
        }
    };
    let cards = (0..app.cards).filter(|i| !app.hidden.contains(i)).map(|i| {
        let hide = icon_button(icons::X, format!("Hide {i}")).plain().on_press(move |app: &mut Dashboard, _| {
            app.hidden.insert(i);
        });
        let title = row((text(format!("Card {i}")).headline(), spacer(), hide));
        card(column((title, body(i))).items(Align::Stretch)).key(i)
    });
    let ranges = segmented([(0, "Day"), (1, "Week"), (2, "Year")], bind!(app.range)).label("Range");
    let content = column((ranges, masonry(260.0, 14.0, cards.collect::<Vec<_>>()))).items(Align::Stretch);
    let page = scroll_page("Overview", content).on_refresh(app.refreshing, |app: &mut Dashboard, cx| {
        app.refreshing = true;
        cx.after(0.4, |app: &mut Dashboard, _| {
            app.refreshing = false;
            let first = app.values.drain(..1.min(app.values.len())).next();
            app.values.extend(first);
        });
    });
    let other = scroll_page("More", grid(120.0, 8.0, (0..20).map(|i| text(format!("Cell {i}")).padding(10.0))));
    let tabs = [tab(0, icons::HOUSE, "Overview").badge(app.cards as i32), tab(1, icons::ELLIPSIS, "More")];
    tab_view(tabs, bind!(app.tab), if app.tab == 0 { page } else { other }).folds_on_scroll().el()
}
pub fn shake_dashboard(r: &mut Rng, app: &mut Dashboard) {
    let odd = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0e30, 1.0e38, 1.0e-30, 0.0, -4.0];
    match r.below(8) {
        0 => app.values.clear(),
        1 => app.values = Dashboard::default().values,
        2 => app.values = (0..r.below(300)).map(|i| (i * 37 % 91) as f32).collect(),
        3 | 4 if !app.values.is_empty() => {
            let i = r.below(app.values.len());
            app.values[i] = r.pick(&odd);
        }
        5 => app.cards = r.below(30),
        6 => app.refreshing ^= true,
        _ => app.hidden.clear(),
    }
}

// ---- a board with cards and an article ------------------------------------------

#[derive(Clone, Debug)]
pub struct Card {
    pub id: u32,
    pub title: String,
    pub pile: usize,
}
#[derive(Clone, Debug)]
pub struct Board {
    pub cards: Vec<Card>,
    pub query: String,
    pub article: Vec<String>,
    pub finding: bool,
    pub about: bool,
    pub taken: u32,
    pub tab: usize,
}
impl Default for Board {
    fn default() -> Self {
        let title = |i: u32| if i.is_multiple_of(5) { String::new() } else { format!("Card {i} מגדלור") };
        Board {
            cards: (0..18).map(|id| Card { id, title: title(id), pile: id as usize % 3 }).collect(),
            query: "l".into(),
            article: (0..12).map(|i| "The lighthouse stands للمنارة since 1890. ".repeat(1 + i % 4)).collect(),
            finding: false,
            about: false,
            taken: 0,
            tab: 0,
        }
    }
}
/// What is dragged from one pile to another.
#[derive(Clone)]
struct CardId(u32);

fn board_menus(app: &Board) -> [(&'static str, Menu<Board>); 2] {
    let go = |tab| move |app: &mut Board, _: &mut Cx| app.tab = tab;
    let last = |app: &mut Board, _: &mut Cx| drop(app.cards.pop());
    [
        (
            "View",
            menu([
                menu_item("Cards").shortcut("cmd+1").on_select(go(0)),
                menu_item("Article").shortcut("cmd+2").on_select(go(1)),
                menu_item("About").on_select(|app: &mut Board, _| app.about = true),
            ]),
        ),
        ("Edit", menu([menu_item("Delete last").on_select(last).disabled(app.cards.is_empty())])),
    ]
}
pub fn board(app: &Board, _: &ViewCx) -> El<Board> {
    let pile = |pile: usize| {
        let cards = app.cards.iter().filter(|c| c.pile == pile).map(|c| {
            let id = c.id;
            let away = move |app: &mut Board, _: &mut Cx| app.cards.retain(|c| c.id != id);
            card(row((text(&c.title).flex(1.0), icon_button(icons::X, "Delete").on_press(away))))
                .draggable(CardId(id))
                .context_menu(menu([menu_item("Delete").on_select(away)]))
                .key(id)
        });
        let cards = column(cards.collect::<Vec<_>>()).gap(8.0).items(Align::Stretch);
        let take = move |app: &mut Board, CardId(id): CardId, _: &mut Cx| {
            app.taken += 1;
            app.cards.iter_mut().filter(|c| c.id == id).for_each(|c| c.pile = pile);
        };
        // The last pile is full at some point.
        scroll(cards).fill().on_drop_if(move |app: &Board, _: &CardId| pile < 2 || app.cards.len() < 15, take)
    };
    let lines = app.article.iter().enumerate().map(|(i, line)| {
        let found = line.match_indices(&app.query).map(|(at, m)| at..at + m.len());
        let line = text(line).highlights(found);
        if i % 3 == 0 { line.link(4..14, |app: &mut Board, _| app.about = true).el() } else { line.el() }
    });
    let article = column((
        search_field(bind!(app.query)).label("Find"),
        selection_area(column((text("The lighthouse").title(), column(lines.collect::<Vec<_>>()))).gap(8.0)),
    ));
    let page = match app.tab {
        0 => row((pile(0), pile(1), pile(2))).gap(12.0).padding(12.0),
        _ => scroll(article.gap(12.0).padding(16.0)).el(),
    };
    let tabs = [tab(0, icons::COLUMNS_3, "Cards"), tab(1, icons::FILE, "Article")];
    let tabs = tab_view(tabs, bind!(app.tab), page);
    column((menu_bar(board_menus(app)), tabs.flex(1.0)))
        .gap(0.0)
        .command_palette(bind!(app.finding), command_palette(board_menus(app)))
        .alert(app.about, |app: &mut Board, _| app.about = false, || dialog("About").cancel("Close"))
}
pub fn shake_board(r: &mut Rng, app: &mut Board) {
    match r.below(8) {
        0 => app.cards.clear(),
        1 if !app.cards.is_empty() => drop(app.cards.remove(r.below(app.cards.len()))),
        2 => app.cards.reverse(),
        3 => app.article.truncate(r.below(12)),
        4 => app.article.push(r.pick(&["", "é", "The light, الضوء", "a\n\nb"]).repeat(1 + r.below(30))),
        5 => app.tab = r.below(2),
        6 => app.finding = !app.finding,
        _ => {
            let id = app.cards.iter().map(|c| c.id + 1).max().unwrap_or(0);
            app.cards.push(Card { id, title: "New".into(), pile: r.below(3) });
        }
    }
}
