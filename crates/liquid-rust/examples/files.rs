//! A small file browser with generated files: a tree of folders, a sortable table, a
//! list with swipe actions and reordering, and a page of options.
//!
//! `cargo run -p liquid-rust --example files`

use std::collections::HashSet;
use std::ops::Range;

use liquid_rust::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Table,
    List,
    Options,
}

/// Names are made from the number when they are needed, because there can be a million.
pub struct File {
    pub id: u32,
    /// What the user called it.
    pub own_name: Option<String>,
    pub kind: usize,
    pub bytes: u64,
    pub days_ago: u32,
}
const KINDS: [(&str, &str, Icon); 4] = [
    ("Document", "txt", icons::FILE_TEXT),
    ("Picture", "png", icons::IMAGE),
    ("Music", "mp3", icons::HEADPHONES),
    ("Movie", "mp4", icons::FILM),
];
impl File {
    pub fn name(&self) -> String {
        if let Some(name) = &self.own_name {
            return name.clone();
        }
        let (kind, extension, _) = KINDS[self.kind];
        format!("{kind} {}.{extension}", self.id)
    }
    fn size(&self) -> String {
        match self.bytes {
            b if b < 1_000_000 => format!("{} KB", b / 1000),
            b => format!("{} MB", Locale::shared().number(b as f64 / 1.0e6, 1)),
        }
    }
    fn modified(&self) -> String {
        match self.days_ago {
            0 => "Today".into(),
            1 => "Yesterday".into(),
            d => format!("{d} days ago"),
        }
    }
}

/// A folder's name, the folders inside it and how many files it has.
struct Folder(&'static str, &'static [usize], u32);
const FOLDERS: [Folder; 9] = [
    Folder("Home", &[1, 2, 3], 12),
    Folder("Documents", &[4, 5], 60),
    Folder("Pictures", &[6, 7], 1200),
    Folder("Archive", &[], 1_000_000),
    Folder("Work", &[8], 340),
    Folder("Letters", &[], 25),
    Folder("Holidays", &[], 5000),
    Folder("Screenshots", &[], 0),
    Folder("Invoices", &[], 48),
];

/// A new name while it is typed.
pub struct Rename {
    id: u32,
    pub name: String,
    pub selected: Range<usize>,
}

pub struct Files {
    pub page: Page,
    pub show_sidebar: bool,
    pub folder: Option<usize>,
    pub open: HashSet<usize>,
    pub files: Vec<File>,
    /// By id, so that sorting and deleting do not select something else.
    pub selected: HashSet<u32>,
    pub rename: Option<Rename>,
    pub sort: Option<TableSort>,
    pub list: ListHandle,
    pub zebra: bool,
    pub details: bool,
    pub more_options: bool,
}
impl Default for Files {
    fn default() -> Self {
        let mut app = Files {
            page: Page::Table,
            show_sidebar: true,
            folder: None,
            open: HashSet::from([0, 1]),
            files: Vec::new(),
            selected: HashSet::new(),
            rename: None,
            sort: None,
            list: ListHandle::default(),
            zebra: false,
            details: true,
            more_options: false,
        };
        app.show(1);
        app
    }
}
impl Files {
    pub fn show(&mut self, folder: usize) {
        self.folder = Some(folder);
        self.files = (1..=FOLDERS[folder].2)
            .map(|id| {
                // Any numbers that look random will do.
                let n = id.wrapping_mul(2_654_435_761) >> 8;
                File {
                    id,
                    own_name: None,
                    kind: n as usize % 4,
                    bytes: 4000 + (n as u64 % 5000).pow(2),
                    days_ago: n % 90,
                }
            })
            .collect();
        self.selected.clear();
        self.sort_files();
        self.list.jump_to(0);
    }
    pub fn sort_files(&mut self) {
        let Some(TableSort { column, descending }) = self.sort else { return };
        self.files.sort_by(|a, b| {
            let order = match column {
                0 => (a.kind, a.id).cmp(&(b.kind, b.id)),
                1 => a.bytes.cmp(&b.bytes),
                _ => a.days_ago.cmp(&b.days_ago),
            };
            if descending { order.reverse() } else { order }
        });
    }
    pub fn delete_selected(&mut self) {
        self.files.retain(|f| !self.selected.contains(&f.id));
        self.selected.clear();
    }
    fn start_rename(&mut self, id: u32, cx: &mut Cx) {
        let Some(name) = self.files.iter().find(|f| f.id == id).map(File::name) else { return };
        self.selected = HashSet::from([id]);
        // Only the name is selected, because the ending seldom changes.
        let selected = 0..name.rfind('.').unwrap_or(name.len());
        self.rename = Some(Rename { id, name, selected });
        cx.focus("rename");
    }
    fn finish_rename(&mut self) {
        let Some(r) = self.rename.take().filter(|r| !r.name.trim().is_empty()) else { return };
        if let Some(f) = self.files.iter_mut().find(|f| f.id == r.id) {
            f.own_name = Some(r.name.trim().to_owned());
        }
    }
    fn reorder(&mut self, r: Reorder) {
        r.apply(&mut self.files);
        self.sort = None;
    }
}

fn sidebar(app: &Files, compact: bool) -> El<Files> {
    // Rows are built later, from the state at that time, so they receive it instead of
    // borrowing it from here. That is why the closures start with `|app: &Files, ..|`.
    outline(
        [0],
        |_: &Files, folder| FOLDERS[*folder].1.to_vec(),
        |app: &Files, folder| {
            let open = app.open.contains(folder) && !FOLDERS[*folder].1.is_empty();
            let folder_icon = icon(if open { icons::FOLDER_OPEN } else { icons::FOLDER });
            row((folder_icon, text(FOLDERS[*folder].0).callout().single_line())).gap(7.0)
        },
    )
    .expanded(bind!(app.open))
    // A plain `bind!(app.folder)` would do if nothing else had to happen.
    .selection(Binding::new(app.folder, move |app: &mut Files, folder, _| {
        app.show(folder.unwrap_or(0));
        // In a narrow window it lies over the files and has done its job now.
        app.show_sidebar &= !compact;
    }))
    .type_to_select(|_, folder| FOLDERS[*folder].0.to_owned())
    .rows(|l| l.content_inset((0.0, 8.0)).label("Folders"))
    .el()
}

fn rename_field(app: &Files) -> El<Files> {
    text_field(bind!(app.rename?.name))
        .label("New name")
        .selection(bind!(app.rename?.selected))
        .on_submit(|app: &mut Files, cx| {
            app.finish_rename();
            cx.focus("files");
        })
        .on_focus_change(|app, focused, _| {
            if !focused {
                app.finish_rename();
            }
        })
        .control_size(ControlSize::Small)
        .shortcut("escape", |app: &mut Files, cx| {
            app.rename = None;
            cx.focus("files");
        })
        .key("rename")
}

fn file_table(app: &Files) -> El<Files> {
    let quiet = |t: String| text(t).secondary().tabular().single_line();
    let t = table(
        [
            table_column("Name", |app: &Files, i| {
                let f = &app.files[i];
                let name = match &app.rename {
                    Some(r) if r.id == f.id => rename_field(app).flex(1.0),
                    _ => text(f.name()).truncate_middle().single_line().el(),
                };
                row((icon(KINDS[f.kind].2).size(15.0).secondary(), name))
            })
            .flex(2.0)
            .min_width(150.0)
            .sortable(),
            table_column("Size", move |app: &Files, i| quiet(app.files[i].size()))
                .width(90.0)
                .align(Align::End)
                .sortable(),
            table_column("Modified", move |app: &Files, i| quiet(app.files[i].modified())).min_width(110.0).sortable(),
        ],
        app.files.len(),
    )
    .label("Files")
    .sort(bind!(app.sort).and_then(|app, _| app.sort_files()))
    .selection_by_key(|app: &Files, i| app.files[i].id, bind!(app.selected))
    .type_to_select(|app: &Files, i| app.files[i].name())
    .handle(&app.list)
    .row_menu(|app: &Files, i| {
        let id = app.files[i].id;
        menu([
            menu_item("Rename").shortcut("f2").on_select(move |app: &mut Files, cx| app.start_rename(id, cx)),
            menu_item("Delete").destructive().on_select(move |app: &mut Files, _| {
                // The menu of a row that is not selected is about that row alone.
                if !app.selected.contains(&id) {
                    app.selected = HashSet::from([id]);
                }
                app.delete_selected();
            }),
        ])
    })
    .rows(|l| l.on_delete(|app: &mut Files, _| app.delete_selected()));
    let t = if app.zebra { t.zebra().el() } else { t.el() };
    t.key("files").shortcut("f2", |app: &mut Files, cx| {
        if let Some(id) = app.selected.iter().next().copied() {
            app.start_rename(id, cx);
        }
    })
}

fn file_list(app: &Files) -> El<Files> {
    let details = app.details;
    lazy_list(app.files.len(), move |app: &Files, i| {
        let f = &app.files[i];
        let r = list_row(f.name()).icon(KINDS[f.kind].2).single_line();
        if details { r.subtitle(f.modified()).detail(f.size()) } else { r }
    })
    .label("Files")
    .separators()
    .selection_by_key(|app: &Files, i| app.files[i].id, bind!(app.selected))
    .type_to_select(|app: &Files, i| app.files[i].name())
    .handle(&app.list)
    .on_reorder(|app, r, _| app.reorder(r))
    .on_delete(|app, _| app.delete_selected())
    .swipe_actions(|_, i| {
        [swipe_action(icons::TRASH, "Delete").destructive().on_press(move |app: &mut Files, _| {
            app.selected = HashSet::from([app.files[i].id]);
            app.delete_selected();
        })]
    })
    .el()
}

fn options(app: &Files, theme: &Theme) -> El<Files> {
    let choice = |title: &str, on: bool| list_row(title).checked(on);
    let c = &theme.colors;
    form((
        section(
            "Table",
            (
                choice("Plain rows", !app.zebra).on_press(|app: &mut Files, _| app.zebra = false),
                choice("Alternating rows", app.zebra).on_press(|app: &mut Files, _| app.zebra = true),
            ),
        )
        .footer("Alternating rows are easier to follow when the window is wide."),
        section(
            "List",
            list_row("Size and date")
                .icon_tile(icons::INFO, c.blue)
                .subtitle("Shown next to the name of each file")
                .checked(app.details)
                .on_press(|app: &mut Files, _| app.details ^= true),
        ),
        section(
            (),
            (
                list_row("Files in this folder").icon_tile(icons::FILES, c.orange).detail(app.files.len().to_string()),
                disclosure(
                    "More",
                    bind!(app.more_options),
                    column((
                        text("Restoring brings back deleted files and their original order.").footnote().secondary(),
                        button("Restore").bordered().on_press(|app: &mut Files, _| {
                            app.sort = None;
                            app.show(app.folder.unwrap_or(0));
                        }),
                    ))
                    .padding((2.0, 0.0, 6.0, 22.0)),
                ),
            ),
        ),
    ))
    .el()
}

fn header(app: &Files, compact: bool) -> El<Files> {
    let pages = [
        (Page::Table, icons::TABLE_2, "Table"),
        (Page::List, icons::LIST, "List"),
        (Page::Options, icons::SLIDERS_HORIZONTAL, "Options"),
    ];
    let number = |n: usize| Locale::shared().number(n as f64, 0);
    let count = match (app.selected.len(), app.files.len()) {
        (0, n) => format!("{} files", number(n)),
        (s, n) => format!("{} of {} files selected", number(s), number(n)),
    };
    let folders = icon_button(icons::PANEL_LEFT, "Show folders").on_press(|app: &mut Files, _| app.show_sidebar = true);
    row((
        (compact || !app.show_sidebar).then(|| folders.padding((0.0, 0.0, 0.0, 4.0))),
        column((
            text(app.folder.map_or("", |f| FOLDERS[f].0)).title3().single_line(),
            text(count).footnote().secondary().tabular().single_line(),
        ))
        .gap(1.0)
        .flex(1.0),
        segmented(pages, bind!(app.page)).label("View").icons_only(),
    ))
    .padding((10.0, 14.0, 10.0, 16.0))
}

pub fn view(app: &Files, cx: &ViewCx) -> El<Files> {
    let compact = cx.is_compact();
    let content = match app.page {
        Page::Options => options(app, &cx.theme),
        _ if app.files.is_empty() => {
            empty_state(icons::FOLDER_OPEN, "This folder is empty").message("Screenshots will show up here.").el()
        }
        Page::Table => file_table(app),
        Page::List => file_list(app),
    };
    let main = column((header(app, compact), divider(), content.flex(1.0))).gap(0.0).items(Align::Stretch);
    split_view(sidebar(app, compact), main).shown(bind!(app.show_sidebar)).width(220.0).el()
}

#[allow(dead_code)]
fn main() -> Result<(), AppError> {
    App::new(Files::default(), view).title("Files").size(860.0, 560.0).run()
}
