//! Plans small events: dates, times, colours, guests and a budget.
//!
//! `cargo run -p liquid-rust --example planner`

use std::time::Duration;

use liquid_rust::*;

pub struct Plan {
    pub title: &'static str,
    pub place: &'static str,
    pub date: Date,
    pub time: Time,
    pub length: Duration,
    pub color: Color,
    pub guests: Vec<&'static str>,
    pub tasks: Vec<(&'static str, bool)>,
    pub spent: f32,
}

pub struct Planner {
    pub today: Date,
    pub day: Date,
    pub plans: Vec<Plan>,
    pub open: usize,
}

impl Planner {
    pub fn new(today: Date) -> Self {
        let plan = |title, place, days, time, minutes: u64, color, spent| Plan {
            title,
            place,
            date: today.add_days(days),
            time,
            length: Duration::from_secs(minutes * 60),
            color: Color::hex(color),
            guests: vec!["Mira Okafor", "Jonas Lind", "Priya Nair", "Tom Reyes", "Elif Kaya", "Noah Berg", "Ana Costa"],
            tasks: vec![("Invitations", true), ("Music", true), ("Catering", false), ("Flowers", false)],
            spent,
        };
        let mut plans = vec![
            plan("Garden party", "Willow lane 4", 3, Time::hm(17, 30), 240, 0x34C26B, 320.0),
            plan("Book club", "Corner café", 8, Time::hm(19, 0), 90, 0x7B61FF, 45.0),
            plan("Lake weekend", "North shore", 16, Time::hm(9, 15), 600, 0xFF7A3D, 610.0),
        ];
        plans[1].guests.truncate(3);
        plans[1].tasks = vec![("Pick a book", true)];
        Planner { today, day: plans[0].date, plans, open: 0 }
    }
    fn plan(&mut self) -> &mut Plan {
        &mut self.plans[self.open]
    }
}

fn done(p: &Plan) -> f32 {
    p.tasks.iter().filter(|t| t.1).count() as f32 / p.tasks.len().max(1) as f32
}

fn sidebar(app: &Planner) -> El<Planner> {
    let days: Vec<_> = app.plans.iter().map(|p| (p.date, p.color)).collect();
    let locale = DateLocale::shared();
    let plans = app.plans.iter().enumerate().map(|(i, p)| {
        let when = format!("{}, {}", locale.format_short(p.date), locale.format_time(p.time));
        let content = row((
            progress_ring(done(p)).size(30.0).label("Prepared").tint(p.color),
            column((text(p.title).headline(), text(when).secondary())).gap(2.0).flex(1.0),
            (i == app.open).then(|| icon(icons::CHECK).size(16.0).color(p.color)),
        ))
        .gap(12.0);
        card(content).padding(14.0).label(p.title).on_press(move |app: &mut Planner, _| {
            app.open = i;
            app.day = app.plans[i].date;
        })
    });
    let calendar = calendar(bind!(app.day))
        .today(app.today)
        .marks(move |d| days.iter().find(|(day, _)| *day == d).map(|(_, c)| *c))
        .on_change(|app: &mut Planner, day, _| {
            if let Some(i) = app.plans.iter().position(|p| p.date == day) {
                app.open = i;
            }
        });
    column((card(calendar), column(plans.collect::<Vec<_>>()).gap(10.0).items(Align::Stretch)))
        .gap(16.0)
        .items(Align::Stretch)
        .el()
}

fn field(name: &str, v: impl View<Planner>) -> El<Planner> {
    row((text(name).secondary().width(76.0), v)).gap(10.0).el()
}

fn details(app: &Planner) -> El<Planner> {
    let p = &app.plans[app.open];
    let when = column((
        field(
            "Date",
            date_picker(p.date).label("Day of the event").today(app.today).on_change(|app: &mut Planner, d, _| {
                app.plan().date = d;
                app.day = d;
            }),
        ),
        field(
            "Starts",
            time_picker(p.time).label("Start").minute_step(5).on_change(|app: &mut Planner, t, _| app.plan().time = t),
        ),
        field(
            "Colour",
            color_well(p.color).label("Colour of the event").on_change(|app: &mut Planner, c, _| app.plan().color = c),
        ),
        field(
            "Lasts",
            duration_wheel(p.length)
                .max_hours(12)
                .minute_step(15)
                .on_change(|app: &mut Planner, d, _| app.plan().length = d),
        ),
    ))
    .gap(12.0);
    let guests = row((
        avatar_stack(p.guests.iter().map(|g| avatar(*g))).max(5),
        text(format!("{} guests", p.guests.len())).secondary(),
    ))
    .gap(12.0);
    let tasks = p.tasks.iter().enumerate().map(|(i, (name, done))| {
        let c = chip(*name).selected(*done).on_change(move |app: &mut Planner, on, _| app.plan().tasks[i].1 = on);
        if *done { c.icon(icons::CHECK) } else { c }
    });
    let left = p.tasks.iter().filter(|t| !t.1).count();
    let title = row((text(p.title).title(), (left > 0).then(|| badge(left as u64).color(p.color).label("open tasks"))));
    column((
        column((title, label(icons::MAP_PIN, p.place).secondary().icon_color(p.color))).gap(6.0),
        card(when),
        card(column((guests, wrap_row(8.0, tasks.collect::<Vec<_>>()))).gap(14.0).items(Align::Stretch)),
    ))
    .gap(16.0)
    .items(Align::Stretch)
    .tint(p.color)
}

fn numbers(app: &Planner, cx: &ViewCx) -> El<Planner> {
    let k = &cx.theme.colors;
    let p = &app.plans[app.open];
    let money = |v: f32| format!("${v:.0}");
    let budget = gauge(p.spent, 0.0..=800.0)
        .label("Spent")
        .format(money)
        .colors([k.green, k.yellow, k.red])
        .show_limits()
        .size(150.0);
    let rings = goal_rings(app.plans.iter().map(|p| goal(p.title, done(p), p.color))).size(84.0);
    let legend = app.plans.iter().map(|p| {
        let share = format!("{:.0}%", done(p) * 100.0);
        row((badge_dot().color(p.color), text(p.title).single_line().flex(1.0), text(share).secondary().tabular()))
            .gap(8.0)
    });
    let spending = bar_chart(app.plans.iter().map(|p| (p.title.split(' ').next().unwrap_or(p.title), p.spent)));
    column((
        card(column((text("Budget").headline(), budget.position_in(Align::Center, Align::Start)))),
        card(column((
            text("Preparations").headline(),
            row((rings, column(legend.collect::<Vec<_>>()).gap(8.0).items(Align::Stretch).flex(1.0))).gap(14.0),
        ))),
        card(column((text("Spending").headline(), spending.label("Spending").format(money))).items(Align::Stretch)),
    ))
    .gap(16.0)
    .items(Align::Stretch)
    .el()
}

pub fn view(app: &Planner, cx: &ViewCx) -> El<Planner> {
    // Three columns, two, or one with the plan above the calendar, as the window allows.
    let page = match cx.size.w {
        w if w >= 980.0 => row((sidebar(app).width(300.0), details(app).flex(1.0), numbers(app, cx).width(290.0))),
        w if w >= 640.0 => {
            let plan = column((details(app), numbers(app, cx))).gap(16.0).items(Align::Stretch);
            row((sidebar(app).width(290.0), plan.flex(1.0)))
        }
        _ => column((details(app), sidebar(app), numbers(app, cx))),
    };
    let align = if cx.is_compact() { Align::Stretch } else { Align::Start };
    let page = page.gap(24.0).items(align).padding(if cx.is_compact() { 16.0 } else { 24.0 }).max_width(1240.0);
    scroll(page.position_in(Align::Center, Align::Start)).el()
}

fn main() -> Result<(), AppError> {
    App::new(Planner::new(Date::today()), view).title("Planner").size(1040.0, 760.0).run()
}
