# Guide

Read the first three sections and you can build most apps; look up the rest when you need it.
All code on this page is compiled by the test suite.

## State and views

An app is a value and a function. The function gets the state and returns the interface:

```rust,no_run
use liquid_rust::*;

#[derive(Default)]
struct Todo {
    draft: String,
    items: Vec<Item>,
}
struct Item {
    title: String,
    done: bool,
}

fn view(app: &Todo, _: &ViewCx) -> El<Todo> {
    let rows = app.items.iter().enumerate().map(|(i, item)| {
        checkbox(&item.title, item.done).on_change(move |app: &mut Todo, done, _| app.items[i].done = done)
    });
    column((
        text("To do").title(),
        text_field(bind!(app.draft)).placeholder("What next?").on_submit(add),
        column(rows),
    ))
    .items(Align::Stretch)
    .padding(20.0)
}

fn add(app: &mut Todo, _: &mut Cx) {
    let title = std::mem::take(&mut app.draft);
    app.items.push(Item { title, done: false });
}

fn main() -> Result<(), AppError> {
    App::new(Todo::default(), view).title("To do").run()
}
```

- **Callbacks** get `&mut` state, and a `Cx` for everything outside of it, such as the
  clipboard, focus, windows and timers. The view function runs again after each callback.
- **`bind!(app.field)`** connects a control to a field, for reading and writing.
  `.and_then(|app, cx| ..)` runs something after each change. For a field inside an
  `Option`, such as a draft that is only there while its sheet is open, write
  `bind!(app.draft?.to)`. The type of that field needs a `Default`, to show while there is
  none.
- **Write the type of the state** in callbacks that use it: `|app: &mut Todo, _| ..`. The
  compiler can rarely work it out by itself.
- **Order of methods:** those of a component come first, such as `.placeholder(..)`, and
  those of every view last, such as `.padding(..)`, `.width(..)` and `.key(..)`.
- **Order of arguments:** what there is to choose from comes before the value, as in
  `slider(0.0..=1.0, bind!(app.volume))`, and an icon before its label.
- **Components** are ordinary functions that return `El<S>`.
- **`with_state`** keeps something that only one view cares about, such as whether a section
  is open, out of the app's state.
- Give items of lists that change a **`.key(id)`**, so that animations and text cursors stay
  with the right item.

### When it does not compile

| The compiler says | It means |
| --- | --- |
| expected `El<App>`, found `Stack<_>` | The view function returns a component. Write `.el()` at its end |
| type annotations needed for `&mut _` | Write the type in the callback: `\|app: &mut App, _\|` |
| `if` and `else` have incompatible types | Write `.el()` after both, or use `cond.then(..)` if there is no `else` |
| the methods of a component come before those of every view | `.padding(..)`, `.tooltip(..)` and the like return a plain `El`. Call `.gap(..)` or `.on_press(..)` before them |
| `..` is not a list of views | More than sixteen children, or things that are not views. Nest them, or use a `Vec` |
| no associated function named `new` found for struct `App` | Your state is called `App` as well. Rename it, or write `liquid_rust::App::new(..)` |
| borrowed data escapes outside of function | A callback uses something of the view. Clone it or copy its id, and write `move` |

## Layout

`row`, `column` and `layers` take a tuple, an array, a `Vec`, a mapped iterator or one
component. Each child can be an `Option`, which takes no space when it is `None`.

```rust
use liquid_rust::*;
struct App { online: bool }
fn header(app: &App) -> El<App> {
    row((
        icon(icons::USER),
        column((text("Ada").headline(), (!app.online).then(|| text("Offline").secondary()))).gap(2.0),
        spacer(),
        button("Message"),
    ))
    .gap(12.0)
    .padding(16.0)
}
```

| To | Use |
| --- | --- |
| Share the remaining space | `.flex(1.0)` or `spacer()` |
| Align across, and along | `.items(Align::Stretch)`, `.justify(Justify::End)` |
| Set a size | `.width(200.0)`, `.max_width(600.0)`, `.fill()` |
| Flow onto new lines | `wrap_row(gap, items)` |
| Fit as many columns as possible | `grid(min_width, gap, items)` |
| Scroll | `scroll(content)`, and `lazy_list` or `lazy_grid` for more than a few hundred things |

Everything is measured in logical pixels, so it has the same size on every screen.

## Glass

Buttons, bars, menus and sheets already are glass. Put your own content on it with `.glass(radius)`:

```rust
use liquid_rust::*;
struct App;
fn badge_on_photo(photo: Image) -> El<App> {
    layers((
        image(photo).fill(),
        text("Kyoto").headline().padding((18.0, 10.0)).glass(Corners::CAPSULE).position_in(Align::Center, Align::End),
    ))
}
```

`.glass_style(style, radius)` takes a `GlassStyle`, where you can set blur, thickness, rim,
colour fringes and tint. The first page of the gallery has a slider for each.

Glass can be read over anything. Small glass, which is buttons, groups in toolbars, tab bars
and glass text fields, turns light over something bright and dark over something dark, with
everything on it. Large glass keeps the appearance of the theme and lets less through instead,
and so does what you put on `.glass(radius)`. If a control of your own is small glass, return
`true` from [`Widget::adapts`](custom-widgets.md). Clear glass (`GlassKind::Clear`) hides next
to nothing, so what stands on it needs a calm background.

Glass looks best over content that is worth seeing through it, and is easiest to read when
there is little of it. Use it for things that float: bars, menus, players. Put the content
itself on plain surfaces with `.background(cx.theme.colors.surface, 16.0)`. Over a photo or
video, `.appearance(Appearance::Dark)` makes the controls inside light on dark.

## Light, dark and accent colour

Apps follow the system. To let the user choose:

```rust
use liquid_rust::*;
struct App;
fn theme_buttons() -> El<App> {
    row((
        button("Dark").on_press(|_: &mut App, cx| cx.set_appearance(Some(Appearance::Dark))),
        button("Like the system").on_press(|_: &mut App, cx| cx.set_appearance(None)),
        button("Pink").on_press(|_: &mut App, cx| cx.set_accent(Some(Color::hex(0xFF2D55)))),
    ))
    .el()
}
```

In views, take colours from `cx.theme.colors` rather than writing them out, and both
appearances will work. Reduced motion, reduced transparency and increased contrast are
followed as well. With `cx.update_settings(..)` an app can also turn them on by itself.

People who have asked their system for larger text get everything larger, icons and spacing
included, so that it still fits together. To the app, the window just seems smaller. That is
why it should work in a narrow one too. `cx.set_zoom(1.25)` does the same for one app, for
commands such as "Zoom in".

Bright colours such as `colors.orange` are made for shapes and too pale for words.
`cx.theme.text_color(c)` gives the shade of a colour that can be read, and
`cx.theme.fill_color(c)` the one to put text on, together with the colour for that text.
The accent colour and `.tint(c)` go through the latter by themselves, so that any colour will
do: a pale one gets dark text, and black turns white in dark mode.

## Navigation

A sidebar on wide windows, tabs on narrow ones:

```rust
use liquid_rust::*;
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Section {
    Inbox,
    Archive,
}
struct Mail {
    section: Section,
    sidebar: bool,
}

fn view(app: &Mail, cx: &ViewCx) -> El<Mail> {
    let page = |s: Section| match s {
        Section::Inbox => scroll_page("Inbox", text("Nothing new")).el(),
        Section::Archive => scroll_page("Archive", text("Empty")).el(),
    };
    if cx.is_compact() {
        let tabs = [
            tab(Section::Inbox, icons::INBOX, "Inbox").badge(3),
            tab(Section::Archive, icons::ARCHIVE, "Archive"),
        ];
        return tab_view(tabs, bind!(app.section), page(app.section)).el();
    }
    let items = [
        sidebar_item(Section::Inbox, "Inbox").icon(icons::INBOX).badge(3),
        sidebar_item(Section::Archive, "Archive").icon(icons::ARCHIVE),
    ];
    split_view(sidebar([sidebar_section("Mail", items)], bind!(app.section)), page(app.section))
        .shown(bind!(app.sidebar))
        .el()
}
```

`cx.is_compact()` is true below 640 pixels.

| For | Use |
| --- | --- |
| A page that scrolls, with a large title | `scroll_page(title, content)` |
| A page that is one long list or grid | `list_page(title, lazy_list(..))` |
| A page that scrolls by itself or not at all | `fixed_page(title, content)` |
| A search field that stays below the title | `.pinned(search_field(..))` on any of these |
| Buttons in the bar | `toolbar(title).trailing(toolbar_group((..)))` in place of the title |
| Pages on top of each other, with a way back | `navigation_stack(path, root, page)` |
| A list beside what is selected in it | `list_detail(list, detail, back)` |

Content passes beneath the bars of a page and comes to rest clear of them. `list_detail`
shows one page at a time where there is no room for two. Inside a `split_view` it makes the
three columns of a mail app:

```rust
use liquid_rust::*;
struct Mail {
    messages: Vec<String>,
    selected: Option<usize>,
    query: String,
    mailbox: usize,
}

fn view(app: &Mail, _: &ViewCx) -> El<Mail> {
    let list = lazy_list(app.messages.len(), |app: &Mail, i| list_row(&app.messages[i]))
        .separators()
        .selection(bind!(app.selected));
    let messages = list_page("Inbox", list).pinned(search_field(bind!(app.query)));
    let message = app.selected.map(|i| scroll_page(&*app.messages[i], text("Hello")));
    let mailboxes = [sidebar_item(0, "Inbox").icon(icons::INBOX), sidebar_item(1, "Sent").icon(icons::SEND)];
    split_view(
        sidebar([sidebar_section("Mailboxes", mailboxes)], bind!(app.mailbox)),
        list_detail(messages, message, |app: &mut Mail, _| app.selected = None)
            .empty(text("No message selected").secondary()),
    )
    .el()
}
```

For a window without the system's title bar, see [Platforms](platforms.md).

## Several windows

All windows show the same state, so what changes in one is up to date in the others:

```rust,no_run
use liquid_rust::*;
#[derive(Default)]
struct Notes {
    text: String,
    locked: bool,
}

fn editor(app: &Notes, _: &ViewCx) -> El<Notes> {
    column((
        text_editor(bind!(app.text)).disabled(app.locked).flex(1.0),
        button("Settings").shortcut("cmd+,", |_: &mut Notes, cx| cx.open_window("settings")),
    ))
    .padding(16.0)
}

fn settings(app: &Notes, _: &ViewCx) -> El<Notes> {
    form(section((), toggle("Lock the text", bind!(app.locked)))).el()
}

fn main() -> Result<(), AppError> {
    let small = WindowOptions { title: "Settings".into(), size: size(360.0, 240.0), ..Default::default() };
    App::new(Notes::default(), editor).title("Notes").window("settings", small, settings).run()
}
```

`cx.open_window` brings a window to the front if it is open already. `cx.close_window()` closes
the one that the callback belongs to. The app ends with its last window, or with `cx.quit()`.

## From one start to the next

| To | Use |
| --- | --- |
| Load something when the app starts | `App::on_start(\|app, cx\| ..)` |
| Keep files in a place of the app's own | `data_folder("org.example.Notes")` |
| Open windows where they were | `App::remember_windows(file)` |
| Save when the app ends | `App::on_quit(\|app\| ..)` |
| Ask about unsaved changes first | `App::on_close(\|app, cx\| ..)`, which returns whether the window may close |

How to store your state is up to you; `serde` with JSON is a common choice. `Date`, `Time` and
`DateTime` turn into text such as `2026-03-01` with `to_string()`, and back with `parse()`.

`History` gives your own data undo and redo. Text fields have theirs already:

```rust
use liquid_rust::*;
struct Board {
    cards: Vec<String>,
    history: History<Vec<String>>,
}

fn remove(app: &mut Board, card: usize) {
    app.history.record(&app.cards); // right before each change
    app.cards.remove(card);
}

fn undo_button(app: &Board) -> El<Board> {
    icon_button(icons::UNDO_2, "Undo")
        .hotkey("cmd+z")
        .on_press(|app: &mut Board, _| app.history.undo(&mut app.cards))
        .disabled(!app.history.can_undo())
        .el()
}
```

Where a few things can be deleted, a message with `.undo(..)` is enough, as the next section shows.

## Menus, sheets and messages

Whether something is open is part of your state:

```rust
use liquid_rust::*;
#[derive(Default)]
struct App {
    photo: Option<String>,
    asking: bool,
    toasts: Toasts<App>,
}

fn view(app: &App, _: &ViewCx) -> El<App> {
    let content = button("Delete").destructive().on_press(|app: &mut App, _| app.asking = true).alert(
        app.asking,
        |app: &mut App, _| app.asking = false,
        || {
            dialog("Delete this photo?")
                .message("It is removed from all albums.")
                .destructive_action("Delete", |app: &mut App, _| {
                    let photo = app.photo.take();
                    app.toasts.push(toast("Deleted").undo(move |app: &mut App, _| app.photo = photo.clone()));
                })
                .cancel("Keep")
        },
    );
    layers((content.center(), toasts(&app.toasts, |app: &mut App| &mut app.toasts)))
}
```

`.sheet`, `.popover` and `.action_sheet` work the same way. `.sheet_for(app.draft.as_ref(), ..)`
is open while there is something to edit, and hands it to the sheet. `menu_button`, `.context_menu`
and `.tooltip` need no state. In a sheet, Enter presses the prominent button. What a message
offers to undo can also be undone with Ctrl+Z, or ⌘Z on a Mac, even after the message has gone.

### The menus of an app

Write the menus once. On Windows and Linux, `menu_bar` is a row at the top of the window. On macOS,
the same menus are in the bar at the top of the screen and take no room in the window:

```rust
use liquid_rust::*;
struct App { grid: bool }

fn menus(app: &App) -> impl View<App> + use<> {
    let grid = menu_item("Grid").shortcut("cmd+g").checked(app.grid);
    menu_bar([
        (
            "File",
            menu([
                menu_item("Settings…").shortcut("cmd+,").on_select(|_, cx| cx.open_window("settings")),
                menu_separator(),
                menu_item("Quit").shortcut("cmd+q").on_select(|_, cx| cx.close_window()),
            ]),
        ),
        ("Edit", edit_menu()),
        ("View", menu([grid.on_select(|app: &mut App, _| app.grid = !app.grid)])),
        ("Help", menu([menu_item("About Shapes").about()])),
    ])
}
```

`edit_menu()` works on the text that has the focus. The shortcuts of all items work everywhere in
the window, and an item is pale while it cannot be used.

On macOS, everything goes where people look for it. The menu with the name of the app gets the
items with the shortcuts `cmd+,` and `cmd+q` and the one that is marked with `.about()`, and it
has the items that all apps have there. The menu for windows is added, and so is Edit if there is
none. An app without a `menu_bar` has these menus as well. They speak the language of the app, and
a menu of yours that is called Edit, Window or Help, in English or in that language, is taken for
the one that the system means. While a window without a `menu_bar` is in use, the bar shows the
menus of the main window.

### A command palette

An app with a menu bar can offer all its commands in a second way. Cmd+K, or Ctrl+K on Windows
and Linux, opens a panel that finds them by a few letters:

```rust
use liquid_rust::*;
struct App { finding: bool, dark: bool, notes: Vec<String> }

fn menus(app: &App) -> [(&'static str, Menu<App>); 2] {
    let new = menu_item("New note").icon(icons::FILE).shortcut("cmd+n");
    let dark = menu_item("Dark mode").checked(app.dark);
    [
        ("File", menu([new.on_select(|app: &mut App, _| app.notes.push(String::new()))])),
        ("View", menu([dark.on_select(|app: &mut App, _| app.dark = !app.dark)])),
    ]
}

fn view(app: &App, _: &ViewCx) -> El<App> {
    column((menu_bar(menus(app)), spacer()))
        .command_palette(bind!(app.finding), command_palette(menus(app)))
}
```

An app without a menu bar passes menus that are only made for the palette. Set `finding` to open
it from a button as well, since not everyone knows the shortcut. The commands that were used last
come first. Give the palette `.recent(bind!(app.recent))` and save that list to keep it for the
next start.

## Long lists

`lazy_list` and `table` only build the rows that are on screen, so a million rows scroll as
smoothly as ten:

```rust
use liquid_rust::*;
struct Library {
    songs: Vec<String>,
    selected: Selection,
}

fn songs(app: &Library) -> El<Library> {
    lazy_list(app.songs.len(), |app: &Library, i| list_row(&app.songs[i]).icon(icons::DISC_3))
        .selection(bind!(app.selected))
        .label("Songs")
        .el()
}
```

Rows are selected with the pointer and the keyboard as people know it from their system.
`.type_to_select(..)` also finds a row by the first letters of its name.

A `Selection` holds positions, so it means other songs once the list is sorted. If rows can
move, let your own ids say what is selected:

```rust
use std::collections::HashSet;
use liquid_rust::*;
struct Song { id: u64, title: String }
struct Library {
    songs: Vec<Song>,
    selected: HashSet<u64>, // or Option<u64> for one at a time
}

fn songs(app: &Library) -> El<Library> {
    lazy_list(app.songs.len(), |app: &Library, i| list_row(&app.songs[i].title))
        .selection_by_key(|app: &Library, i| app.songs[i].id, bind!(app.selected))
        .on_delete(|app, _| app.songs.retain(|s| !app.selected.contains(&s.id)))
        .el()
}
```

Two kinds of list have a method of their own. `.section_title(|app, i| ..)` puts headings between
rows, which stay in view until the next one comes. `.starts_at_end()` is for conversations: the
list opens at its last row and follows new ones while the user is there.
`.on_start_reached(..)` loads what came before, and `.row_key(..)` keeps what is on screen where
it is while older rows are added.

### Thousands of photos

`lazy_grid` is a `lazy_list` that puts as many cells next to each other as fit, like `grid` does
for a few. It takes the least width of a cell and the space between them first, and then the same
as `lazy_list`:

```rust
use liquid_rust::*;
struct Photo { id: u64, small: Image, month: String }
struct Library {
    photos: Vec<Photo>,
    selected: Selection,
    scroll: ListHandle,
}

fn library(app: &Library) -> El<Library> {
    let photo = |app: &Library, i: usize| image(app.photos[i].small.clone()).aspect_ratio(1.0).radius(8.0);
    let grid = lazy_grid(120.0, 10.0, app.photos.len(), photo)
        .row_key(|app, i| app.photos[i].id)
        .section_title(|app, i| app.photos[i].month.clone())
        .selection(bind!(app.selected))
        .handle(&app.scroll);
    list_page("Library", grid).el()
}
```

The arrow keys go in all four directions, and dragging from the space between cells selects those
within a rectangle. With `.on_reorder(..)`, cells can be dragged to another place. A `.row_key(..)`
lets them glide there when others are added or removed. When the window changes its width, what is
at the top stays there.

A `table` has columns that can be sorted and resized. A narrow window has no room for them, so
show a `lazy_list` with a `.subtitle(..)` there: `cx.is_compact()` tells which one to build.

Rows are built while the list scrolls, after the view function has returned. That is why the
closure gets the state again. Clone other things that it needs into it, such as
`let theme = cx.theme.clone();`.

### Other views with a lot in them

The view function runs after everything the user does, which is quick for a few hundred
elements. If something much larger stands next to a text field, `memo` leaves it as it is until
the data that it shows has changed:

```rust
use liquid_rust::*;
struct Shop {
    search: String,
    orders: Vec<(String, u32)>,
}

fn view(app: &Shop, _: &ViewCx) -> El<Shop> {
    let orders = memo(&app.orders, |app: &Shop| {
        let row = |(name, count): &(String, u32)| row((text(name), spacer(), text(count.to_string())));
        column(app.orders.iter().map(row).collect::<Vec<_>>())
    });
    column((search_field(bind!(app.search)), scroll(orders))).el()
}
```

The first argument has to contain all of the app's state that the view uses. What is missing
there does not show up when it changes.

## Opening and saving files

`cx.pick_file`, `cx.pick_files`, `cx.pick_folder` and `cx.save_file` show the dialogs of the
system. The interface goes on meanwhile, and your function runs once something was chosen:

```rust
use liquid_rust::*;
#[derive(Default)]
struct App {
    text: String,
    error: Option<String>,
}

fn open(_: &mut App, cx: &mut Cx) {
    let dialog = FileDialog::new().filter("Text", ["txt", "md"]);
    cx.pick_file(dialog, |app: &mut App, path, _| match std::fs::read_to_string(path) {
        Ok(text) => app.text = text,
        Err(e) => app.error = Some(e.to_string()),
    });
}

fn save(_: &mut App, cx: &mut Cx) {
    let dialog = FileDialog::new().filter("Text", ["txt"]).name("Untitled.txt");
    cx.save_file(dialog, |app: &mut App, path, _| {
        app.error = std::fs::write(path, &app.text).err().map(|e| e.to_string());
    });
}

let mut h = Harness::new(App::default(), |app: &App, _: &ViewCx| {
    column((text(&app.text), button("Open…").on_press(open), button("Save…").on_press(save)))
        .shortcut("cmd+o", open)
        .shortcut("cmd+s", save)
});
h.click_label("Open…");
h.choose_files(["Cargo.toml"]); // answers for the user, as tests have no dialogs
assert!(h.state.text.contains("[package]"));
```

`.folder(path)` says where to begin, and `.title(..)` what is on top. Read and write large files
with `cx.spawn`, so that nothing waits for them. `cx.reveal_file(path)` shows a file in the
Finder, the Explorer or the file manager of the desktop, and `cx.open_url("https://..")` opens a
link in the browser.

## Pictures

`Image::decode` reads PNG and JPEG files. Large ones take a while, so do it on another thread and
keep the result in your state. A clone of an `Image` shares its pixels:

```rust
use liquid_rust::*;
#[derive(Default)]
struct App {
    photo: Option<Image>,
}

fn open(file: std::path::PathBuf, cx: &mut Cx) {
    cx.spawn(
        move || Image::decode(&std::fs::read(file).ok()?).ok(),
        |app: &mut App, photo, _| app.photo = photo,
    );
}

fn photo(app: &App) -> El<App> {
    match &app.photo {
        Some(photo) => image(photo.clone()).fit().radius(12.0).height(200.0).el(),
        None => skeleton().height(200.0).el(),
    }
}
```

Icons need no files. All of [Lucide](https://lucide.dev/icons) is in `icons`, and only those that
an app uses end up in it.

## Dragging to other views

A view that is `.draggable(value)` can be dragged to any view of the window with `.on_drop` for
the same type of value. A type of your own keeps songs from landing where only albums belong:

```rust
use std::collections::HashSet;
use liquid_rust::*;
#[derive(Clone, PartialEq)]
enum Place { Library, Playlist(u32) }

#[derive(Clone)]
struct Songs(Vec<u64>);

struct App { songs: Vec<(u64, String)>, selected: HashSet<u64>, place: Place }

impl App {
    fn add(&mut self, playlist: u32, songs: Songs) { /* .. */ }
}

fn view(app: &App, _: &ViewCx) -> El<App> {
    let songs = lazy_list(app.songs.len(), |app: &App, i| {
        let (id, title) = app.songs[i].clone();
        list_row(title).draggable_with(
            // Whoever drags one of the selected songs means all of them.
            move |app: &App| match app.selected.contains(&id) {
                true => Songs(app.selected.iter().copied().collect()),
                false => Songs(vec![id]),
            },
            |_, songs| text(format!("{} songs", songs.0.len())),
        )
    })
    .selection_by_key(|app: &App, i| app.songs[i].0, bind!(app.selected));

    let places = [sidebar_item(Place::Library, "Library"), sidebar_item(Place::Playlist(1), "Morning")];
    let places = sidebar([sidebar_section("", places)], bind!(app.place)).on_drop_if(
        |_: &App, place, _: &Songs| *place != Place::Library,
        |app, place, songs, _| {
            if let Place::Playlist(id) = place {
                app.add(id, songs);
            }
        },
    );
    split_view(places, songs).el()
}
```

The place under the pointer lights up if it takes what is dragged, and lists scroll while the
pointer is near their edge. Escape gives up. A finger has to rest on the view for a moment first,
so that it can still scroll, and gets the context menu if it does not move after that. In a list
with `.on_reorder`, rows change places inside it and go to other views once they leave it. A
`column` with `.on_drop_between(..)` takes things between its children, such as the cards of a board,
and shows a line where they would go.

Dragging needs a steady hand and a pointer. Always offer another way as well, such as a
`.context_menu` with "Add to playlist": it opens with a right click, the keyboard and screen
readers.

## Searching in text

`highlights` marks what a search has found, in a `text` as well as in a field. `selection`
tells the app what is selected in a field and selects something else when the app changes it,
which also scrolls there:

```rust
use liquid_rust::*;
use std::ops::Range;
#[derive(Default)]
struct App {
    note: String,
    query: String,
    selected: Range<usize>,
}
impl App {
    fn matches(&self) -> Vec<Range<usize>> {
        self.note.match_indices(&self.query).map(|(i, m)| i..i + m.len()).filter(|r| !r.is_empty()).collect()
    }
    fn find_next(&mut self, cx: &mut Cx) {
        let all = self.matches();
        let next = all.iter().position(|r| r.start >= self.selected.end).unwrap_or(0);
        if let Some(r) = all.get(next) {
            self.selected = r.clone();
            cx.announce(format!("Match {} of {}", next + 1, all.len()));
        }
    }
}

fn view(app: &App, _: &ViewCx) -> El<App> {
    column((
        search_field(bind!(app.query)).on_submit(|app: &mut App, cx| app.find_next(cx)),
        text_editor(bind!(app.note)).highlights(app.matches()).selection(bind!(app.selected)).flex(1.0),
    ))
    .el()
}
```

The `notes` example does this. It also gives headings a style of their own with `.spans(..)`.

## Keyboard and screen readers

Controls bring their keys and their names along. What is left to you:

- Name what has no words: `icon_button(icon, "Add")`, or `.access_label("Add")` on a view of
  your own. Both `.on_tap(..).access_label("Add")` and the other way round make a button of
  that name.
- Move the focus with `cx.focus(key)` when an action needs it, such as to the field that is
  wrong. After something is deleted, open or select what comes next, so that the keys go on.
  Lists with `.on_delete(..)` do so themselves.
- Say with `cx.announce(..)` what others only see, such as how many results there are.
- Give buttons a `.hotkey(..)`, which is shown when the pointer rests on them, and other
  actions a `.shortcut(..)`. Ctrl+F goes to a search field, the arrow keys go through lists and
  grids, F6 goes from pane to pane, and Ctrl+Tab from tab to tab, without your help.

Small controls react to fingers in an area of 44 points, whatever their size.

## Other languages

Name the languages in which your app has its own text. The user gets the one that they read
best, by the settings of their system:

```rust
use liquid_rust::*;
struct App;

fn view(_: &App, cx: &ViewCx) -> El<App> {
    let hello = match cx.locale.language() {
        "de" => "Guten Tag",
        "ar" => "مرحبًا",
        _ => "Hello",
    };
    text(hello).title().el()
}

fn app() -> liquid_rust::App<App> {
    liquid_rust::App::new(App, view).languages(["en", "de", "ar"])
}
```

The first one is for everybody who reads none of them. `cx.set_language(Some("de"))` changes
it at any time, for a menu in your app, and `None` follows the system again.

Components then say their own few words, such as "Back" and "Copy", in the same language.
They know Arabic, Chinese (simplified and traditional), Czech, Danish, Dutch, English,
Finnish, French, German, Hebrew, Hindi, Hungarian, Indonesian, Italian, Japanese, Korean,
Norwegian, Persian, Polish, Portuguese (of Brazil and Portugal), Russian, Spanish, Swedish,
Thai, Turkish, Ukrainian and Vietnamese. Without `languages`, everything stays in English,
because a window that is half translated is worse than one that is not.

For any other language, or to change a word, use `translate` and `DateLocale`. The words are
listed in `BUILT_IN_WORDS`:

```rust
use liquid_rust::*;

translate(|word| match word {
    "Dismiss" => Some("Got it".into()),
    _ => None,
});
DateLocale { week_start: Weekday::Monday, ..DateLocale::default() }.set_default();
```

### Dates and numbers

How these are written depends on where the user lives, not on the language of the app. So
dates, times and numbers in components follow the region of the user even in an app that is
only in English: the order of day and month, twelve or 24 hours, the first day of the week
and the decimal sign. Names of months and the digits of Arabic and Persian come with the
language. In fields, people type and paste dates in their own order and with any digits.
Write what is in your own text in the same way:

```rust
use liquid_rust::*;

fn summary(day: Date, total: f64, cx: &ViewCx) -> String {
    let l = &cx.locale;
    // "31 Jan 2026: 1,234.50" in Britain
    format!("{}: {}", l.dates().format_short(day), l.number(total, 2))
}
```

`l.percent(0.25)` writes percentages, and `l.parse_number(text)` reads what somebody typed.
Outside of views there is `Locale::shared()`. To settle on one region, set
`Settings::region`. All dates are those of the Gregorian calendar; there is no support for
others, such as the Persian or the Buddhist one.

### Right to left

Interfaces in Arabic, Hebrew, Persian and so on are mirrored by themselves once the app
names such a language. `App::direction` and `cx.set_direction` are for an app that wants
something else.

```rust
use liquid_rust::*;
struct App {
    volume: f32,
}

fn view(app: &App, _: &ViewCx) -> El<App> {
    let playback = row((
        icon_button(icons::REWIND, "رجوع").on_press(|_: &mut App, _| {}),
        icon_button(icons::FAST_FORWARD, "تقديم").on_press(|_: &mut App, _| {}),
    ));
    column((
        slider(0.0..=1.0, bind!(app.volume)).label("الصوت"),
        playback.direction(LayoutDirection::LeftToRight),
        button("English").on_press(|_: &mut App, cx| cx.set_language(Some("en"))),
    ))
    .el()
}

fn app() -> liquid_rust::App<App> {
    liquid_rust::App::new(App { volume: 0.5 }, view).languages(["ar", "en"])
}
```

Go on writing views as if they ran from left to right. Rows start at the right, and what you
say about left and right means the other side: `Insets { left: .. }`, offsets, corners,
`Edge::Left` and the arrow keys. Sliders, progress bars, charts, calendars and menus run from
right to left, pages slide in from the left, and arrows and chevrons are turned round.

Some things stay as they are:

- Text reads as its language does. Its default alignment follows the interface, except that
  the lines of a `text_editor` start where their own language does.
- The buttons of the window are where the system has them, and toolbars make room for them.
- Clocks, times, progress rings, spinners, key caps and shortcuts such as `alt+left`.
- Pictures, and icons that do not point anywhere. `Icon::is_directional` tells which do.

Media controls should not be mirrored either, but only you know which ones they are. Put
`.direction(LayoutDirection::LeftToRight)` on them, as above. It works on any view, also the
other way round.

## Slow work

Callbacks run on the interface thread, so anything slow belongs on another one:

```rust
use liquid_rust::*;
#[derive(Default)]
struct App {
    loading: bool,
    text: String,
}

fn load(app: &mut App, cx: &mut Cx) {
    app.loading = true;
    cx.spawn(
        || std::fs::read_to_string("notes.txt"),
        |app: &mut App, result, _| {
            app.loading = false;
            app.text = result.unwrap_or_else(|e| format!("Could not load: {e}"));
        },
    );
}
```

That goes for reading pictures, too: `Image::decode` takes about a tenth of a second for the
photo of a phone. Show a `spinner()` until it is there.

What comes back from another thread, or from a dialog for files, runs in the main window as long as
that is open. So `cx.close_window()` there closes the main window, whoever has asked.

`cx.after(seconds, ..)` runs something later. For news that keep coming, such as those of a
network connection, `cx.proxy()` gives you a handle that can update the app from any thread and
from any async runtime. It is often made in `App::on_start`:

```rust
use liquid_rust::*;
struct Chat {
    messages: Vec<String>,
}

fn connect(incoming: std::sync::mpsc::Receiver<String>, cx: &mut Cx) {
    let app = cx.proxy();
    std::thread::spawn(move || {
        for message in incoming {
            app.update(|app: &mut Chat, _| app.messages.push(message));
        }
    });
}
```

## Tests

`Harness` runs an interface without a window. It clicks, types and finds things by the same
names a screen reader uses, so tests also catch controls that have none:

```rust
use liquid_rust::*;

let mut h = Harness::new(0, |n: &i32, _| {
    column((text(format!("Count: {n}")), button("Add").on_press(|n: &mut i32, _| *n += 1))).el()
});
h.click_label("Add");
assert_eq!(h.state, 1);
assert!(h.exists("Count: 1"));
```

`h.screenshot("name")` saves what it looks like to `out/name.png`, next to your `Cargo.lock`.
Use `h.key(..)`, `h.type_text(..)` and `h.shortcut("cmd+z")` for the keyboard, and
`Harness::with_size` for narrow windows. Clicks let animations finish and keys do not, so call
`h.settle()` before a screenshot of what was typed.

| To | Use |
| --- | --- |
| Change the state from outside | `h.update(\|app\| ..)`, or `h.with_cx(\|app, cx\| ..)` to call something that needs a `Cx` |
| Let animations finish | `h.settle()` |
| Wait for work on other threads | `h.wait_until(\|app\| !app.loading)` |
| See it in dark mode | `h.set_appearance(Appearance::Dark)` |

## Build settings

Text is slow to draw without optimisation. Put this into your `Cargo.toml` to keep debug
builds smooth:

```toml
[profile.dev.package."*"]
opt-level = 2
```

The first build compiles about 250 crates on Linux and 160 on Windows and macOS, which takes a
few minutes. After that only your own code is compiled.

A debug build tells you in the terminal about code that cannot work, such as opening a window
that was never registered. Everything else that goes wrong is said through the
[`log`](https://docs.rs/log) crate. To see it, add `env_logger`, call `env_logger::init()` first
in `main`, and set `RUST_LOG=warn`.

When your app is ready for others, see [how to ship it](platforms.md#building).
