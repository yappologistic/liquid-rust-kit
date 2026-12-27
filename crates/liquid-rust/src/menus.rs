//! The menus of an app as the system shows them, which is what macOS does with the bar at the
//! top of the screen: with everything that all apps have there, and as a list of what is new
//! since the last time. What needs macOS itself is in `macos.rs`, so this can be tested anywhere.

use crate::widgets::editing::{EditCommand, Edits};
use crate::widgets::menu::{Kind, Mark, Menus};
use crate::words::tr;
use crate::{Icon, Key, Locale, Menu, MenuItem, Modifiers, NamedKey, Shortcut};

/// What the system does by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Native {
    About,
    Hide,
    HideOthers,
    ShowAll,
    Close,
    Minimize,
    Zoom,
    BringToFront,
}
/// What choosing an item does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    /// It opens a menu, or is a line or a title.
    Nothing,
    /// Runs the item that has this place in the menus of the app. See [`find`].
    Own(Vec<usize>),
    Edit(EditCommand),
    /// Ends the app if it agrees.
    Quit,
    Native(Native),
}
/// Menus to which the system adds something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Ordinary,
    /// What other apps can do with a selection.
    Services,
    /// The windows of the app.
    Window,
    /// A search for commands.
    Help,
}
/// An item, or a menu with its title.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub kind: Kind,
    pub label: String,
    pub icon: Option<Icon>,
    pub keys: Option<Shortcut>,
    pub on: bool,
    pub enabled: bool,
    pub act: Act,
    pub place: Place,
    pub items: Option<Vec<Entry>>,
}
impl Entry {
    fn new(kind: Kind, label: String) -> Self {
        let (act, place) = (Act::Nothing, Place::Ordinary);
        Entry { kind, label, icon: None, keys: None, on: false, enabled: true, act, place, items: None }
    }
    fn line() -> Self {
        Entry::new(Kind::Separator, String::new())
    }
    fn menu(label: String, items: Vec<Entry>) -> Self {
        Entry { items: Some(items), ..Entry::new(Kind::Item, label) }
    }
    fn native(label: String, keys: &str, n: Native) -> Self {
        Entry { keys: Shortcut::parse(keys), act: Act::Native(n), ..Entry::new(Kind::Item, label) }
    }
    fn edit(c: EditCommand, can: &Edits) -> Self {
        let label = in_menus(tr(c.name()));
        let (icon, keys) = (Some(c.icon()), Some(c.shortcut()));
        Entry { icon, keys, enabled: can.has(c), act: Act::Edit(c), ..Entry::new(Kind::Item, label) }
    }
    fn has(&self, f: &dyn Fn(&Entry) -> bool) -> bool {
        f(self) || self.items.iter().flatten().any(|e| e.has(f))
    }
    /// Whether the window that is in use should get the keys of the item, and not the menu. The
    /// focus comes first there, as it does everywhere, and what the window knows by itself would
    /// otherwise happen twice.
    fn is_for_window(&self) -> bool {
        !matches!(self.act, Act::Quit | Act::Native(Native::Hide | Native::HideOthers))
    }
}

/// The keys of an item as macOS writes them: a character, and what to hold.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Keys {
    pub key: String,
    pub mods: Modifiers,
}
impl Keys {
    /// `None` for keys that macOS cannot show in a menu.
    pub fn new(s: &Shortcut) -> Option<Self> {
        // Keys that write nothing have characters of their own, which only macOS uses.
        let private = |c: u32| char::from_u32(c).unwrap_or_default().to_string();
        let key = match &s.key {
            Key::Character(c) => c.to_lowercase(),
            Key::Named(n) => match n {
                NamedKey::Enter => "\r".into(),
                NamedKey::Escape => "\u{1b}".into(),
                NamedKey::Space => " ".into(),
                NamedKey::Tab => "\t".into(),
                NamedKey::Backspace => "\u{8}".into(),
                NamedKey::Delete => private(0xF728),
                NamedKey::ArrowUp => private(0xF700),
                NamedKey::ArrowDown => private(0xF701),
                NamedKey::ArrowLeft => private(0xF702),
                NamedKey::ArrowRight => private(0xF703),
                NamedKey::Home => private(0xF729),
                NamedKey::End => private(0xF72B),
                NamedKey::PageUp => private(0xF72C),
                NamedKey::PageDown => private(0xF72D),
                n => private(0xF704 + format!("{n:?}").strip_prefix('F')?.parse::<u32>().ok()? - 1),
            },
            _ => return None,
        };
        Some(Keys { key, mods: s.mods })
    }
    /// Whether these were pressed. What a key writes depends on what is held and on the keyboard
    /// layout, so there are several answers to what the pressed key is.
    pub fn are(&self, pressed: &[String], mods: Modifiers) -> bool {
        // Whether a symbol needs Shift depends on the layout, too.
        let symbol = self.key.chars().all(|c| c.is_ascii_punctuation());
        let mods = if symbol { Modifiers { shift: self.mods.shift, ..mods } } else { mods };
        // The key for deleting backwards writes the character that means deleting forwards.
        let same = |p: &String| p.to_lowercase() == self.key || p == "\u{7f}" && self.key == "\u{8}";
        self.mods == mods && pressed.iter().any(same)
    }
}
/// The keys that the menus must leave to the window. If the menus are those of another window,
/// the one in use does not know the app's own shortcuts, so the menu runs them.
pub(crate) fn keys_for_window(all: &[Entry], borrowed: bool) -> Vec<Keys> {
    fn collect(all: &[Entry], borrowed: bool, out: &mut Vec<Keys>) {
        for e in all {
            let own = matches!(e.act, Act::Own(_));
            if e.is_for_window() && !(own && borrowed) {
                out.extend(e.keys.as_ref().and_then(Keys::new));
            }
            collect(e.items.as_deref().unwrap_or_default(), borrowed, out);
        }
    }
    let mut out = Vec::new();
    collect(all, borrowed, &mut out);
    out
}

/// English menus on macOS begin every word with a capital letter.
fn in_menus(label: String) -> String {
    if Locale::shared().language() != "en" {
        return label;
    }
    let mut first = true;
    let capital = |c: char| if std::mem::replace(&mut first, c == ' ') { c.to_ascii_uppercase() } else { c };
    label.chars().map(capital).collect()
}

/// What decides whether items can be chosen.
pub(crate) struct Has {
    /// No dialog has to be answered first.
    pub open: bool,
    pub edits: Edits,
}

/// The item at a place in the menus: the number of the menu, then that of the item, then that
/// of an item in its submenu and so on.
pub(crate) fn find<'a, S: 'static>(menus: &'a Menus<S>, path: &[usize]) -> Option<&'a MenuItem<S>> {
    let (first, rest) = path.split_first()?;
    let (last, between) = rest.split_last()?;
    let mut menu = &menus.get(*first)?.1;
    for i in between {
        menu = menu.items.get(*i)?.submenu.as_ref()?;
    }
    menu.items.get(*last)
}

/// What the user reads on the way to the item at `path`.
pub(crate) fn names<S: 'static>(menus: &Menus<S>, path: &[usize]) -> Option<Vec<String>> {
    let title = menus.get(*path.first()?)?.0.to_string();
    let items = (2..=path.len()).map(|n| Some(find(menus, &path[..n])?.label.clone()));
    std::iter::once(Some(title)).chain(items).collect()
}

fn entries<S: 'static>(m: &Menu<S>, path: &mut Vec<usize>, has: &Has) -> Vec<Entry> {
    let mut all = Vec::new();
    for (i, item) in m.items.iter().enumerate() {
        path.push(i);
        all.push(entry(item, path, has));
        path.pop();
    }
    all
}
fn entry<S: 'static>(i: &MenuItem<S>, path: &mut Vec<usize>, has: &Has) -> Entry {
    if let Some(c) = i.edit {
        let e = Entry::edit(c, &has.edits);
        return Entry { enabled: e.enabled && !i.disabled, ..e };
    }
    // One that is pale does not open.
    let items = i.submenu.as_ref().filter(|_| i.enabled()).map(|m| entries(m, path, has));
    let act = if i.kind != Kind::Item || i.submenu.is_some() { Act::Nothing } else { Act::Own(path.clone()) };
    Entry {
        icon: i.icon,
        keys: i.shortcut.clone(),
        on: matches!(i.mark, Some(Mark::Check(true) | Mark::Radio(true))),
        enabled: i.kind != Kind::Item || i.enabled() && (has.open || items.is_some()),
        act,
        items,
        ..Entry::new(i.kind, i.label.clone())
    }
}

/// The whole bar. `menus` are those of the app, whose name is `app`.
pub(crate) fn bar<S: 'static>(menus: &Menus<S>, app: &str, has: Has) -> Vec<Entry> {
    let all = menus.iter().enumerate();
    let mut own: Vec<_> = all.map(|(i, (t, m))| Entry::menu(t.clone(), entries(m, &mut vec![i], &has))).collect();
    let first = app_menu(menus, &mut own, app);
    own.iter_mut().for_each(tidy);
    own.retain(|m| m.items.as_ref().is_some_and(|i| !i.is_empty()));
    complete_edit_menu(&mut own, &has.edits);
    complete_window_menu(&mut own);
    if let Some(i) = titled(&own, "Help") {
        own[i].place = Place::Help;
    }
    own.insert(0, first);
    own
}

/// The menu with the name of the app, with what belongs there from the app's own menus.
fn app_menu<S: 'static>(menus: &Menus<S>, own: &mut Vec<Entry>, app: &str) -> Entry {
    let mut take = |is: &dyn Fn(&MenuItem<S>) -> bool| {
        take(own, &|e| matches!(&e.act, Act::Own(path) if find(menus, path).is_some_and(is)))
    };
    let about = take(&|i| i.about);
    let settings = take(&|i| has_keys(&i.shortcut, "cmd+,"));
    let quit = take(&|i| has_keys(&i.shortcut, "cmd+q"));
    let does_something =
        |e: &Entry| matches!(&e.act, Act::Own(path) if find(menus, path).is_some_and(|i| i.action.is_some()));
    let named = |words: &str| tr(words).replace("{name}", app);
    let native = |words: &str, keys, n| Entry::native(named(words), keys, n);

    let mut items = vec![match about {
        Some(e) => Entry { icon: None, ..e },
        None => native("About {name}", "", Native::About),
    }];
    items.extend(settings.into_iter().flat_map(|e| [Entry::line(), e]));
    let services = Entry { place: Place::Services, ..Entry::menu(tr("Services"), Vec::new()) };
    items.extend([
        Entry::line(),
        services,
        Entry::line(),
        native("Hide {name}", "cmd+h", Native::Hide),
        native("Hide Others", "cmd+alt+h", Native::HideOthers),
        native("Show All", "", Native::ShowAll),
        Entry::line(),
        Entry {
            keys: Shortcut::parse("cmd+q"),
            // The app's own one cannot be reached while a dialog is open. This one can.
            act: quit.filter(|e| e.enabled && does_something(e)).map_or(Act::Quit, |e| e.act),
            ..Entry::new(Kind::Item, named("Quit {name}"))
        },
    ]);
    Entry::menu(app.to_owned(), items)
}

fn complete_edit_menu(own: &mut Vec<Entry>, can: &Edits) {
    if own.iter().any(|m| m.has(&|e| matches!(e.act, Act::Edit(_)))) {
        return;
    }
    let missing = |c: &EditCommand| !own.iter().any(|m| m.has(&|e| e.keys == Some(c.shortcut())));
    let (history, rest): (Vec<_>, Vec<_>) =
        EditCommand::ALL.into_iter().filter(missing).partition(|c| *c <= EditCommand::Redo);
    let mut items: Vec<_> = history.into_iter().map(|c| Entry::edit(c, can)).collect();
    items.push(Entry::line());
    items.extend(rest.into_iter().map(|c| Entry::edit(c, can)));
    // Where the app has none, it goes behind the menu for files.
    let after = titled(own, "File").map_or(0, |i| i + 1);
    complete(own, "Edit", after, items);
}
fn complete_window_menu(own: &mut Vec<Entry>) {
    let closes = own.iter().any(|m| m.has(&|e| has_keys(&e.keys, "cmd+w")));
    let native = |word: &str, keys, n| Entry::native(tr(word), keys, n);
    let mut items = vec![native("Minimize", "cmd+m", Native::Minimize), native("Zoom", "", Native::Zoom)];
    if !closes {
        items.insert(0, native("Close", "cmd+w", Native::Close));
    }
    items.extend([Entry::line(), native("Bring All to Front", "", Native::BringToFront)]);
    let before = titled(own, "Help").unwrap_or(own.len());
    let i = complete(own, "Window", before, items);
    own[i].place = Place::Window;
}
/// Adds items to the menu with this title. Without one, a new menu goes to `at`. Returns where
/// the menu is.
fn complete(own: &mut Vec<Entry>, title: &str, at: usize, items: Vec<Entry>) -> usize {
    let i = titled(own, title).unwrap_or_else(|| {
        own.insert(at, Entry::menu(tr(title), Vec::new()));
        at
    });
    let all = own[i].items.get_or_insert_default();
    all.push(Entry::line());
    all.extend(items);
    tidy(&mut own[i]);
    i
}

fn has_keys(s: &Option<Shortcut>, keys: &str) -> bool {
    s.is_some() && *s == Shortcut::parse(keys)
}
/// An app that is not translated has English titles whatever the language is.
fn titled(own: &[Entry], word: &str) -> Option<usize> {
    let title = tr(word);
    own.iter().position(|m| m.label == title || m.label == word)
}
/// Takes out the first entry that `is` accepts.
fn take(all: &mut Vec<Entry>, is: &dyn Fn(&Entry) -> bool) -> Option<Entry> {
    if let Some(i) = all.iter().position(is) {
        return Some(all.remove(i));
    }
    all.iter_mut().filter_map(|e| e.items.as_mut()).find_map(|i| take(i, is))
}
/// Removes lines that separate nothing.
fn tidy(menu: &mut Entry) {
    let Some(items) = &mut menu.items else { return };
    let mut after_line = true;
    items.retain(|e| {
        let line = e.kind == Kind::Separator;
        let keep = !(line && after_line);
        after_line = line;
        keep
    });
    items.pop_if(|e| e.kind == Kind::Separator);
    items.iter_mut().for_each(tidy);
}

/// One step from what the system shows to what it should show. Paths count from the bar, and
/// each step builds upon those before it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Insert(Vec<usize>, Entry),
    Remove(Vec<usize>),
    /// The entry looks or acts differently. The items of a menu are not part of this.
    Update(Vec<usize>, Entry),
}
impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Change::Insert(at, e) => write!(f, "insert {:?} at {at:?}", e.label),
            Change::Remove(at) => write!(f, "remove what is at {at:?}"),
            Change::Update(at, e) => write!(f, "update {:?} at {at:?}", e.label),
        }
    }
}

/// How to get from `old` to `new`. An item stays the same one while its menu is open, even if
/// its label changes.
pub(crate) fn changes(old: &[Entry], new: &[Entry]) -> Vec<Change> {
    let mut out = Vec::new();
    compare(old, new, &mut Vec::new(), &mut out);
    out
}
fn compare(old: &[Entry], new: &[Entry], path: &mut Vec<usize>, out: &mut Vec<Change>) {
    let fits = |a: &Entry, b: &Entry| (a.kind, a.place, a.items.is_some()) == (b.kind, b.place, b.items.is_some());
    // The system has put its own items into those that have a place, so they stay.
    let same = |(a, b): &(&Entry, &Entry)| fits(a, b) && (a.label == b.label || a.place != Place::Ordinary);
    let (mut start, mut end) = (old.len(), 0);
    if old.len() != new.len() || !old.iter().zip(new).all(|(a, b)| fits(a, b)) {
        start = old.iter().zip(new).take_while(same).count();
        end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(same).count();
    }
    let at = |path: &[usize], i: usize| [path, &[i]].concat();
    for i in (start..old.len() - end).rev() {
        out.push(Change::Remove(at(path, i)));
    }
    for (i, e) in new.iter().enumerate().take(new.len() - end).skip(start) {
        out.push(Change::Insert(at(path, i), e.clone()));
    }
    let kept = (0..start).map(|i| (i, i)).chain((0..end).map(|i| (old.len() - end + i, new.len() - end + i)));
    for (a, i) in kept {
        let (a, b) = (&old[a], &new[i]);
        if a == b {
            continue;
        }
        let head = |e: &Entry| Entry { items: None, ..e.clone() };
        if head(a) != head(b) {
            out.push(Change::Update(at(path, i), head(b)));
        }
        if let (Some(a), Some(b)) = (&a.items, &b.items) {
            path.push(i);
            compare(a, b, path, out);
            path.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::menu::{edit_menu, menu, menu_header, menu_item, menu_separator};
    use crate::{Cx, icons};

    type App = Vec<&'static str>;
    const OPEN: Has = Has { open: true, edits: Edits::ALL };

    fn item(label: &str, keys: &str) -> MenuItem<App> {
        let i = menu_item(label).on_select(|_: &mut App, _: &mut Cx| {});
        if keys.is_empty() { i } else { i.shortcut(keys) }
    }
    fn own(menus: impl IntoIterator<Item = (&'static str, Menu<App>)>) -> Vec<(String, Menu<App>)> {
        menus.into_iter().map(|(t, m)| (t.to_owned(), m)).collect()
    }
    /// One line for each entry, as a person would describe it.
    fn text(all: &[Entry]) -> String {
        fn add(all: &[Entry], depth: usize, out: &mut String) {
            for e in all {
                let mut line = match e.kind {
                    Kind::Separator => "-".to_owned(),
                    Kind::Header => format!("# {}", e.label),
                    Kind::Item => e.label.clone(),
                };
                if let Some(Shortcut { key, mods }) = &e.keys {
                    // Labels of shortcuts look different on each system, but not without modifiers.
                    let key = Shortcut { key: key.clone(), mods: Modifiers::NONE }.label();
                    let command = if cfg!(target_os = "macos") { mods.meta } else { mods.ctrl };
                    let held = [(command, "cmd+"), (mods.alt, "alt+"), (mods.shift, "shift+")];
                    let held: String = held.iter().filter(|h| h.0).map(|h| h.1).collect();
                    line += &format!(" [{held}{key}]");
                }
                line += if e.on { " on" } else { "" };
                line += if e.enabled { "" } else { " pale" };
                out.push_str(&format!("{}{line}\n", "  ".repeat(depth)));
                add(e.items.as_deref().unwrap_or_default(), depth + 1, out);
            }
        }
        let mut out = String::new();
        add(all, 0, &mut out);
        out
    }
    fn titles(all: &[Entry]) -> Vec<&str> {
        all.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn an_app_without_menus_has_what_every_app_has() {
        let all = bar::<App>(&[], "Notes", Has { open: true, edits: Edits::default() });
        let want = "\
Notes
  About Notes
  -
  Services
  -
  Hide Notes [cmd+H]
  Hide Others [cmd+alt+H]
  Show All
  -
  Quit Notes [cmd+Q]
Edit
  Undo [cmd+Z] pale
  Redo [cmd+shift+Z] pale
  -
  Cut [cmd+X] pale
  Copy [cmd+C] pale
  Paste [cmd+V] pale
  Select All [cmd+A] pale
Window
  Close [cmd+W]
  Minimize [cmd+M]
  Zoom
  -
  Bring All to Front
";
        assert_eq!(text(&all), want);
    }

    #[test]
    fn what_belongs_into_the_menu_of_the_app_moves_there() {
        let file = menu([
            item("New", "cmd+n"),
            item("Close tab", "cmd+w"),
            menu_separator(),
            item("Preferences", "cmd+,"),
            menu_separator(),
            item("Leave", "cmd+q"),
        ]);
        let menus =
            own([("File", file), ("View", menu([item("Ruler", "")])), ("Help", menu([item("Me", "").about()]))]);
        let all = bar(&menus, "Notes", OPEN);
        let want = "\
Notes
  Me
  -
  Preferences [cmd+,]
  -
  Services
  -
  Hide Notes [cmd+H]
  Hide Others [cmd+alt+H]
  Show All
  -
  Quit Notes [cmd+Q]
File
  New [cmd+N]
  Close tab [cmd+W]
Edit
";
        assert!(text(&all).starts_with(want), "{}", text(&all));
        // Help would be empty, and Close would have the same shortcut as closing a tab.
        assert_eq!(titles(&all), ["Notes", "File", "Edit", "View", "Window"]);
        assert_eq!(titles(all[4].items.as_ref().unwrap())[0], "Minimize");
        // What has moved still finds its item.
        let app = all[0].items.as_ref().unwrap();
        for (i, label) in [(0, "Me"), (2, "Preferences"), (app.len() - 1, "Leave")] {
            let Act::Own(path) = &app[i].act else { panic!("{:?}", app[i]) };
            assert_eq!(find(&menus, path).unwrap().label, label);
        }
        // One that does nothing by itself leaves that to the system.
        let quiet = own([("File", menu([menu_item("Quit").shortcut("cmd+q")]))]);
        assert_eq!(bar(&quiet, "Notes", OPEN)[0].items.as_ref().unwrap().last().unwrap().act, Act::Quit);
        // While a dialog is open, its item for quitting cannot be used, but quitting is possible.
        let all = bar(&menus, "Notes", Has { open: false, edits: Edits::ALL });
        assert_eq!(all[0].items.as_ref().unwrap().last().unwrap().act, Act::Quit);
        assert!(!all[1].items.as_ref().unwrap()[0].enabled);
    }

    #[test]
    fn standard_menus_join_those_of_the_app() {
        let edit = menu([item("Undo", "cmd+z"), item("Find", "cmd+f")]);
        let menus = own([("Edit", edit), ("Window", menu([item("Notes", "")])), ("Help", menu([item("Manual", "")]))]);
        let all = bar(&menus, "Notes", OPEN);
        let of = |i: usize| titles(all[i].items.as_ref().unwrap());
        assert_eq!(titles(&all), ["Notes", "Edit", "Window", "Help"]);
        assert_eq!(of(1), ["Undo", "Find", "", "Redo", "", "Cut", "Copy", "Paste", "Select All"]);
        assert_eq!(of(2), ["Notes", "", "Close", "Minimize", "Zoom", "", "Bring All to Front"]);
        assert_eq!([all[2].place, all[3].place], [Place::Window, Place::Help]);
        // One that is written with `edit_menu` is complete, whatever its title is.
        let menus = own([("Change", edit_menu().and([item("Find", "cmd+f")]))]);
        let all = bar(&menus, "Notes", OPEN);
        assert_eq!(titles(&all), ["Notes", "Change", "Window"]);
        assert_eq!(all[1].items.as_ref().unwrap()[4].act, Act::Edit(EditCommand::Copy));
    }

    #[test]
    fn items_keep_what_they_look_like() {
        let more = menu([item("Big", "").checked(true), item("Small", "").checked(false)]);
        let view = menu([
            menu_header("Show"),
            item("Ruler", "cmd+r").icon(icons::RULER).checked(true),
            item("Grid", "").disabled(true),
            menu_item("Size").submenu(more.clone()),
            menu_item("Colour").submenu(more).disabled(true),
        ]);
        let all = bar(&own([("View", view)]), "Notes", OPEN);
        let i = titles(&all).iter().position(|t| *t == "View").unwrap();
        let want = "\
View
  # Show
  Ruler [cmd+R] on
  Grid pale
  Size
    Big on
    Small
  Colour pale
";
        assert_eq!(text(&all[i..=i]), want);
        assert_eq!(all[i].items.as_ref().unwrap()[1].icon, Some(icons::RULER));
    }

    fn apply(all: &mut Vec<Entry>, c: Change) {
        fn at<'a>(all: &'a mut Vec<Entry>, path: &[usize]) -> &'a mut Vec<Entry> {
            path.iter().fold(all, |all, i| all[*i].items.as_mut().unwrap())
        }
        match c {
            Change::Insert(p, e) => at(all, &p[..p.len() - 1]).insert(p[p.len() - 1], e),
            Change::Remove(p) => drop(at(all, &p[..p.len() - 1]).remove(p[p.len() - 1])),
            Change::Update(p, e) => {
                let old = &mut at(all, &p[..p.len() - 1])[p[p.len() - 1]];
                *old = Entry { items: old.items.take(), ..e };
            }
        }
    }

    #[test]
    fn changes_lead_from_one_to_the_other_and_are_few() {
        let file = |n: usize, on: bool| {
            let recent = menu((0..n).map(|i| item(&format!("Note {i}"), "")));
            menu([
                item("New", "cmd+n").checked(on),
                menu_item("Recent").submenu(recent),
                menu_separator(),
                item("Print", ""),
            ])
        };
        let all = |m: Vec<(&'static str, Menu<App>)>| bar(&own(m), "Notes", OPEN);
        let states = [
            Vec::new(),
            all(vec![]),
            all(vec![("File", file(2, false))]),
            all(vec![("File", file(2, true))]),
            all(vec![("File", file(5, true)), ("View", menu([item("Ruler", "")]))]),
            all(vec![("View", menu([item("Ruler", ""), item("Grid", "")]))]),
            all(vec![("Help", menu([item("Manual", "")])), ("Window", menu([item("List", "")]))]),
        ];
        for old in &states {
            for new in &states {
                let mut now = old.clone();
                let steps = changes(old, new);
                assert_eq!(steps.is_empty(), old == new);
                steps.into_iter().for_each(|c| apply(&mut now, c));
                assert_eq!(&now, new);
            }
        }
        // A tick is one step, and so is one more note.
        assert_eq!(changes(&states[2], &states[3]).len(), 1);
        let more = all(vec![("File", file(3, true))]);
        assert!(matches!(&changes(&states[3], &more)[..], [Change::Insert(p, _)] if *p == [1, 1, 2]));
        // A label that changes while the menu is open does not replace the item.
        let named = |l| all(vec![("File", menu([item("New", ""), item(l, "")]))]);
        assert!(matches!(&changes(&named("Undo typing"), &named("Undo cut"))[..], [Change::Update(..)]));
        // Neither does the menu to which the system has added the windows go, in any language.
        let window = |l| [Entry { place: Place::Window, ..Entry::menu(l, Vec::new()) }];
        let mut more = vec![Entry::menu("Ablage".into(), Vec::new())];
        more.extend(window("Fenster".into()));
        let steps = changes(&window("Window".into()), &more);
        assert!(matches!(&steps[..], [Change::Insert(..), Change::Update(..)]));
    }

    #[test]
    fn keys_as_macos_writes_them() {
        let keys = |s: &str| Keys::new(&Shortcut::parse(s).unwrap()).unwrap().key;
        let all = ["shift+S", "cmd+plus", "enter", "f1", "f12", "up", "delete"].map(keys);
        assert_eq!(all, ["s", "+", "\r", "\u{f704}", "\u{f70f}", "\u{f700}", "\u{f728}"]);

        let are = |s: &str, pressed: &[&str], mods: Modifiers| {
            let pressed: Vec<_> = pressed.iter().map(|p| p.to_string()).collect();
            Keys::new(&Shortcut::parse(s).unwrap()).unwrap().are(&pressed, mods)
        };
        let cmd = Modifiers::COMMAND;
        let shifted = Modifiers { shift: true, ..cmd };
        assert!(are("cmd+s", &["s"], cmd) && !are("cmd+s", &["s"], shifted));
        assert!(are("cmd+shift+z", &["Z", "z"], shifted) && !are("cmd+shift+z", &["z"], cmd));
        // Only with Shift on this keyboard.
        assert!(are("cmd+plus", &["+", "="], shifted) && are("cmd+shift+3", &["#", "3"], shifted));
        assert!(are("cmd+backspace", &["\u{7f}"], cmd));
    }

    #[test]
    fn the_window_gets_all_keys_but_those_of_the_system() {
        let all = bar(&own([("File", menu([item("New", "cmd+n")]))]), "Notes", OPEN);
        let keys = |borrowed| keys_for_window(&all, borrowed).into_iter().map(|k| k.key).collect::<String>();
        assert_eq!(keys(false), "nzzxcvawm");
        // A window without menus does not know the shortcuts of the app.
        assert_eq!(keys(true), "zzxcvawm");
    }
}
