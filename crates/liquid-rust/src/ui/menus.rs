//! Menus that the system shows for the app, and what they and [`edit_menu`](crate::edit_menu())
//! do to the text that has the focus.

use super::*;
#[cfg(any(test, target_os = "macos"))]
use crate::menus::{Entry as MenuEntry, Has, bar, find, names};
use crate::widgets::editing::EditCommand;
use crate::widgets::menu::title_type;

#[cfg(any(test, target_os = "macos"))]
type Menus<S> = Rc<crate::widgets::menu::Menus<S>>;
#[cfg(any(test, target_os = "macos"))]
fn menus_in<S: 'static>(el: &El<S>) -> Option<Menus<S>> {
    if el.w.inert() || el.node.env.disabled {
        return None;
    }
    el.w.menus().or_else(|| el.children.iter().find_map(menus_in))
}

#[cfg(any(test, target_os = "macos"))]
impl<S: 'static> Ui<S> {
    fn menus(&self) -> Option<Menus<S>> {
        self.root.as_ref().and_then(menus_in)
    }
    /// Whether the interface has a [`menu_bar`](crate::menu_bar()).
    pub fn has_menus(&self) -> bool {
        self.menus().is_some()
    }
    /// What the bar at the top of the screen should show while this window is in use, or the
    /// menus of `main` if this one has none.
    pub fn system_menus(&self, main: Option<&Ui<S>>, app: &str) -> Vec<MenuEntry> {
        self.speak();
        let own = self.menus();
        let from = if own.is_some() { Some(self) } else { main };
        let menus = own.or_else(|| main?.menus());
        // A dialog has to be answered first.
        let open = from.is_some_and(|ui| ui.modal().is_none());
        // A panel of the system has the keyboard, and only it knows what it can do.
        let edits = if self.core.window_active { self.core.edits.or(self.core.own_edits) } else { Edits::ALL };
        bar(menus.as_deref().unwrap_or_default(), app, Has { open, edits })
    }
    /// Runs an item of the app's own menus, which is at `path`. Returns whether there is such an
    /// item and it can be chosen.
    pub fn choose(&mut self, app: &mut S, now: f64, path: &[usize]) -> bool {
        self.speak();
        (self.core.now, self.core.cause) = (now, now);
        // Its action may be about a row that is gone since, or another one by now.
        let chosen = self.menus().and_then(|m| names(&m, path));
        self.catch_up(app);
        let Some(menus) = self.menus().filter(|_| self.modal().is_none()) else { return false };
        if names(&menus, path) != chosen {
            return false;
        }
        let Some(item) = find(&menus, path).filter(|i| i.enabled()) else { return false };
        if let Some(a) = &item.action {
            a(app, &mut Cx { core: &mut self.core });
            self.core.changed = true;
            self.core.rebuild = true;
        }
        true
    }

    /// Does something to the text that has the focus.
    pub fn edit(&mut self, app: &mut S, now: f64, c: EditCommand) {
        self.speak();
        self.core.now = now;
        self.press(app, c);
    }
}

impl<S: 'static> Ui<S> {
    /// Notes for which commands the app has shortcuts of its own.
    pub(super) fn note_own_edits(&mut self) {
        // A dialog has to be answered first, but a menu only offers them.
        let blocked = self.overlays.iter().any(|o| o.spec.modal && !o.spec.menu && !o.leaving);
        let own = |c: EditCommand| self.shortcuts.iter().any(|s| s.2 == c.shortcut());
        self.core.own_edits = Edits::new(|c| !blocked && own(c));
    }
    /// The same as pressing its keys, so that everything that knows those keys knows the command.
    fn press(&mut self, app: &mut S, c: EditCommand) {
        let Shortcut { key, mods } = c.shortcut();
        self.catch_up(app);
        self.key(app, KeyEvent { key, text: None, mods, repeat: false }, true);
        self.flush(app);
        self.core.frame = true;
    }
    /// Does what was chosen from an [`edit_menu`](crate::edit_menu()), once the menu is gone and
    /// the text has the focus again.
    pub(super) fn run_edit(&mut self, app: &mut S) {
        if !self.core.focus.is_some_and(|f| self.borrows(f))
            && let Some(c) = self.core.edit.take()
        {
            self.press(app, c);
        }
    }

    /// Whether an element only has the focus while a menu is in use.
    fn borrows(&self, id: Id) -> bool {
        match self.locate(id) {
            Some((Layer::Overlay(i), _)) => self.overlays[i].spec.menu,
            _ => self.find(id).is_some_and(|e| e.w.state_type() == title_type()),
        }
    }
    /// Tells an element that it has lost the focus, but text only once a menu does not just borrow
    /// it: to the user, what is selected stays selected. Returns whether `new` just gets it back.
    pub(super) fn lend(&mut self, app: &mut S, old: Option<Id>, new: Option<Id>) -> bool {
        let lent = new.is_some_and(|n| self.borrows(n));
        match old {
            Some(o) if lent && self.core.edits != Edits::default() && self.lender.is_none() => {
                self.lender = Some(o);
                self.core.ime_area = None;
            }
            Some(o) if self.lender != Some(o) => {
                self.send(app, o, &Event::FocusOut, false);
            }
            _ => {}
        }
        if lent {
            return false;
        }
        let lender = self.lender.take();
        if new.is_some() && new == lender {
            return true;
        }
        if let Some(l) = lender {
            self.send(app, l, &Event::FocusOut, false);
        }
        // What has the focus now says what it can do when it is painted.
        self.core.edits = Edits::default();
        self.core.menus_changed = true;
        false
    }
}

#[cfg(test)]
mod tests {
    use crate::menus::{Act, Entry, changes};
    use crate::widgets::editing::EditCommand;
    use crate::*;

    #[derive(Default)]
    struct App {
        text: String,
        ruler: bool,
        asks: bool,
        log: Vec<&'static str>,
    }
    fn view(app: &App, _: &ViewCx) -> El<App> {
        let view = menu([menu_item("Ruler").shortcut("cmd+r").checked(app.ruler).on_select(|a: &mut App, _| {
            a.ruler = !a.ruler;
            a.log.push("ruler");
        })]);
        let copy = menu_item("Copy note").shortcut("cmd+shift+c").on_select(|a: &mut App, _| a.log.push("note"));
        column((
            menu_bar([("Edit", edit_menu().and([copy])), ("View", view)]),
            text_field(bind!(app.text)).label("Field"),
            button("Below").on_press(|_, _| {}),
        ))
        .gap(10.0)
        .items(Align::Start)
        .align(Align::Stretch)
        .alert(app.asks, |a: &mut App, _| a.asks = false, || dialog("Sure?").cancel("No"))
    }
    fn harness() -> Harness<App> {
        let mut h = Harness::with_size(App::default(), 400.0, 300.0, view);
        h.ui.core.system_menus = true;
        h.ui.invalidate();
        h.settle();
        h
    }
    fn entries(h: &Harness<App>) -> Vec<Entry> {
        h.ui.system_menus(None, "Notes")
    }
    fn get<'a>(all: &'a [Entry], label: &str) -> &'a Entry {
        fn find<'a>(all: &'a [Entry], label: &str) -> Option<&'a Entry> {
            all.iter().find_map(|e| if e.label == label { Some(e) } else { find(e.items.as_deref()?, label) })
        }
        find(all, label).unwrap_or_else(|| panic!("no {label}"))
    }
    /// What the shell does with an item that was chosen.
    fn choose(h: &mut Harness<App>, label: &str) {
        let now = h.now();
        let e = get(&entries(h), label).clone();
        assert!(e.enabled, "{label} is pale");
        match e.act {
            Act::Own(path) => assert!(h.ui.choose(&mut h.state, now, &path)),
            Act::Edit(c) => h.ui.edit(&mut h.state, now, c),
            other => panic!("{other:?}"),
        }
        h.settle();
    }

    #[test]
    fn an_item_that_was_chosen_too_late_does_nothing() {
        struct Notes(Vec<&'static str>, Vec<&'static str>);
        let mut h = Harness::with_size(Notes(vec!["Tea", "Milk"], vec![]), 400.0, 300.0, |n: &Notes, _: &ViewCx| {
            let delete = |(i, l): (usize, &&'static str)| {
                menu_item(*l).on_select(move |n: &mut Notes, _| {
                    let gone = n.0.remove(i);
                    n.1.push(gone);
                })
            };
            menu_bar([("Delete", menu(n.0.iter().enumerate().map(delete)))])
        });
        h.ui.core.system_menus = true;
        h.ui.invalidate();
        h.settle();
        // Another window or a thread has changed something, and this window has not drawn since.
        h.state.0.remove(0);
        h.ui.invalidate();
        assert!(!h.ui.choose(&mut h.state, 9.0, &[0, 1]), "there is no second one any more");
        h.state.0.insert(0, "Rice");
        h.ui.invalidate();
        assert!(!h.ui.choose(&mut h.state, 9.0, &[0, 0]), "that is another one now");
        assert_eq!(h.state.1, [""; 0]);
        assert!(h.ui.choose(&mut h.state, 9.0, &[0, 0]));
        assert_eq!(h.state.1, ["Rice"]);
    }

    #[test]
    fn menus_of_the_system_take_no_room_in_the_window_and_keep_their_shortcuts() {
        let mut h = harness();
        assert_eq!(h.get("Field").rect.y, 0.0, "neither the bar nor a gap below it");
        assert!(!h.nodes().iter().any(|n| n.role == accesskit::Role::MenuBar));
        h.shortcut("cmd+r");
        h.settle();
        assert_eq!(h.state.log, ["ruler"], "once");
        assert!(get(&entries(&h), "Ruler").on);
        choose(&mut h, "Ruler");
        assert_eq!(h.state.log, ["ruler", "ruler"]);
        assert!(!get(&entries(&h), "Ruler").on);
    }

    #[test]
    fn menus_only_need_a_look_when_something_may_have_changed() {
        let mut h = harness();
        h.click_label("Field");
        h.settle();
        h.ui.core.menus_changed = false;
        // The caret blinks and the pointer moves.
        h.run(2.0);
        h.move_to(h.get("Below").rect.center());
        h.settle();
        assert!(!h.ui.core.menus_changed);
        // The first character makes undoing and selecting possible.
        let before = entries(&h);
        h.type_text("a");
        h.settle();
        assert!(h.ui.core.menus_changed);
        assert_eq!(changes(&before, &entries(&h)).len(), 2);
        // The second one changes nothing in the menus.
        let before = entries(&h);
        h.type_text("b");
        h.settle();
        assert_eq!(changes(&before, &entries(&h)), []);
    }

    #[test]
    fn the_edit_menu_of_the_system_works_on_the_text_that_has_the_focus() {
        let mut h = harness();
        let can = |h: &Harness<App>| {
            let all = entries(h);
            let e = ["Undo", "Redo", "Cut", "Copy", "Paste", "Select All"].map(|l| get(&all, l).enabled);
            e.map(|e| if e { '+' } else { '-' }).iter().collect::<String>()
        };
        assert_eq!(can(&h), "------");
        h.click_label("Field");
        h.type_text("one");
        h.settle();
        assert_eq!(can(&h), "+---++");
        choose(&mut h, "Select All");
        assert_eq!(can(&h), "+-++++");
        choose(&mut h, "Cut");
        assert_eq!(h.clipboard().as_deref(), Some("one"));
        assert_eq!(h.state.text, "");
        choose(&mut h, "Paste");
        choose(&mut h, "Paste");
        assert_eq!(h.state.text, "oneone");
        choose(&mut h, "Undo");
        choose(&mut h, "Redo");
        assert_eq!(h.state.text, "oneone");
        h.key(NamedKey::Tab);
        h.settle();
        assert_eq!(can(&h), "------");
        // A panel of the system knows by itself what it can do.
        h.input(Input::WindowActive(false));
        h.settle();
        assert_eq!(can(&h), "++++++");
        assert_eq!(get(&entries(&h), "Paste").act, Act::Edit(EditCommand::Paste));
    }

    #[test]
    fn a_dialog_has_to_be_answered_before_the_menus_can_be_used() {
        let mut h = harness();
        let Act::Own(path) = get(&entries(&h), "Ruler").act.clone() else { panic!() };
        h.update(|a| a.asks = true);
        h.settle();
        let all = entries(&h);
        assert!(!get(&all, "Ruler").enabled && !get(&all, "Copy note").enabled);
        // It could be chosen just before the dialog opened.
        let now = h.now();
        assert!(!h.ui.choose(&mut h.state, now, &path));
        h.key(NamedKey::Escape);
        h.settle();
        assert!(h.state.log.is_empty());
        choose(&mut h, "Copy note");
        assert_eq!(h.state.log, ["note"]);
    }

    #[test]
    fn a_window_without_menus_shows_those_of_the_main_window() {
        let h = harness();
        let mut other = Harness::with_size(App::default(), 200.0, 100.0, |app: &App, _: &ViewCx| {
            text_field(bind!(app.text)).label("Name")
        });
        other.click_label("Name");
        other.type_text("x");
        other.settle();
        let all = other.ui.system_menus(Some(&h.ui), "Notes");
        assert!(!other.ui.has_menus() && h.ui.has_menus());
        assert!(get(&all, "Ruler").enabled);
        // The text is in the window that is in use.
        assert!(get(&all, "Undo").enabled);
        let alone = other.ui.system_menus(None, "Notes");
        assert_eq!(alone.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), ["Notes", "Edit", "Window"]);
    }
}
