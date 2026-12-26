//! Puts into words what the accessibility interface of Linux has no other way to say.
//!
//! AT-SPI knows names, descriptions and numbers. What a menu to choose from is set to, whether
//! a branch is open or which way a table is sorted would get lost on the way, so all of that
//! becomes part of the description. Screen readers say it after the name, and again when it
//! changes under the focus.

use std::collections::{HashMap, HashSet};

use accesskit::{HasPopup, Node, NodeId, Role, SortDirection, TreeUpdate};

use crate::words::tr;

pub(crate) fn put_into_words(mut t: TreeUpdate) -> TreeUpdate {
    name_rows(&mut t);
    keep_selections_quiet(&mut t);
    say_errors_once(&mut t);
    for (_, n) in &mut t.nodes {
        if n.role() == Role::AlertDialog {
            // Orca reads all the text in it.
            n.clear_description();
        }
        let words: Vec<String> =
            [value(n), state(n), n.description().map(str::to_owned)].into_iter().flatten().collect();
        if !words.is_empty() {
            n.set_description(words.join(". "));
        }
    }
    t
}

/// Orca reads the description of what has the focus, also when that changes. The error that it
/// repeats does not have to be announced as well.
fn say_errors_once(t: &mut TreeUpdate) {
    let focus = t.nodes.iter().find(|n| n.0 == t.focus).and_then(|n| n.1.description()).map(str::to_owned);
    let Some(said) = focus.filter(|d| !d.is_empty()) else { return };
    for (_, n) in &mut t.nodes {
        if n.live().is_some() && n.label().or(n.value()).is_some_and(|w| said.contains(w)) {
            n.clear_live();
        }
    }
}

/// Orca follows every selection that changes or appears, also one in a list that does not have
/// the focus. After every dialog it would read what is selected in the sidebar behind it. So
/// lists and trees only tell what is selected in them while the focus is there.
fn keep_selections_quiet(t: &mut TreeUpdate) {
    let mut parents = HashMap::new();
    let mut at = Some(t.focus);
    for (id, n) in &t.nodes {
        parents.extend(n.children().iter().map(|c| (*c, *id)));
        if *id == t.focus {
            at = n.active_descendant().or(at);
        }
    }
    let up = |id: NodeId| parents.get(&id).copied();
    let path: HashSet<_> = std::iter::successors(at, |id| up(*id)).collect();
    let list: HashMap<_, _> =
        t.nodes.iter().map(|(id, n)| (*id, matches!(n.role(), Role::ListBox | Role::Tree))).collect();
    for (id, n) in &mut t.nodes {
        if matches!(n.role(), Role::ListBoxOption | Role::TreeItem) {
            let own = std::iter::successors(up(*id), |id| up(*id)).find(|id| list.get(id) == Some(&true));
            if own.is_some_and(|l| !path.contains(&l)) {
                n.clear_selected();
            }
        }
    }
}

/// Names the rows of tables after what is in them. Without that the arrow keys would go from
/// one nameless row to the next.
fn name_rows(t: &mut TreeUpdate) {
    fn words<'a>(all: &HashMap<NodeId, &'a Node>, n: &'a Node, out: &mut Vec<&'a str>) {
        if n.is_hidden() {
            return;
        }
        match n.label().or(n.value()).filter(|w| !w.is_empty()) {
            Some(w) => out.push(w),
            None => n.children().iter().filter_map(|c| all.get(c)).for_each(|c| words(all, c, out)),
        }
    }
    let all: HashMap<_, _> = t.nodes.iter().map(|(id, n)| (*id, n)).collect();
    let name = |n: &Node| {
        let nameless = n.role() == Role::Row && n.is_selected().is_some() && n.label().is_none_or(str::is_empty);
        nameless.then(|| {
            let mut out = Vec::new();
            words(&all, n, &mut out);
            out.join(", ")
        })
    };
    let names: Vec<_> = t.nodes.iter().map(|(_, n)| name(n)).collect();
    for ((_, n), name) in t.nodes.iter_mut().zip(names) {
        if let Some(name) = name {
            n.set_label(name);
        }
    }
}

/// The value, unless it can be told as it is.
fn value(n: &mut Node) -> Option<String> {
    let known = matches!(
        n.role(),
        Role::Label
            | Role::ListBoxOption
            | Role::TextRun
            | Role::TextInput
            | Role::MultilineTextInput
            | Role::SearchInput
            | Role::PasswordInput
            | Role::EditableComboBox
    );
    let v = n.value().filter(|v| !known && !v.is_empty())?.to_owned();
    if let Some(number) = n.numeric_value() {
        if let Ok(shown) = v.trim_end_matches('%').parse::<f64>()
            && (n.role() == Role::ProgressIndicator || !v.ends_with('%'))
        {
            // Without the many digits that nobody sees.
            n.set_numeric_value(shown);
            return None;
        }
        if n.role() != Role::ProgressIndicator || !number.is_finite() {
            // Otherwise a bare number is read along with "3 of 5 stars".
            n.clear_numeric_value();
        }
    }
    Some(v)
}

fn state(n: &Node) -> Option<String> {
    let word =
        match (n.sort_direction(), n.has_popup(), n.is_expanded()) {
            (Some(SortDirection::Ascending), ..) => "Sorted in ascending order",
            (Some(SortDirection::Descending), ..) => "Sorted in descending order",
            // Orca knows by itself that there is more to choose from in these.
            (_, Some(HasPopup::Menu), _) if n.role() != Role::ComboBox => "Menu",
            (_, None, Some(open)) if !matches!(n.role(), Role::ColorWell | Role::DateInput | Role::TimeInput) => {
                if open { "Expanded" } else { "Collapsed" }
            }
            _ => return None,
        };
    Some(tr(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    /// The description and the number of a component once it has been put into words.
    fn said<S: 'static>(state: S, label: &str, view: fn(&S, &ViewCx) -> El<S>) -> (String, Option<f64>) {
        let h = Harness::new(state, view);
        let id = h.get(label).id;
        let n = put_into_words(h.access_tree()).nodes.into_iter().find(|n| n.0 == id).map(|n| n.1);
        n.map(|n| (n.description().unwrap_or_default().to_owned(), n.numeric_value())).unwrap_or_default()
    }

    #[test]
    fn values_and_states_are_put_into_words() {
        let sort = |v: &u8, _: &ViewCx| picker([(0, "Newest"), (1, "Oldest")], *v).label("Sort by").el();
        assert_eq!(said(1, "Sort by", sort), ("Oldest".into(), None));
        let stars = |v: &f32, _: &ViewCx| rating(*v).on_change(|v: &mut f32, n, _| *v = n).label("Rating").el();
        assert_eq!(said(4.0, "Rating", stars), ("4 of 5 stars".into(), None));
        let more = |open: &bool, _: &ViewCx| disclosure("More", *open, text("Hidden")).el();
        assert_eq!(said(false, "More", more).0, "Collapsed");
        assert_eq!(said(true, "More", more).0, "Expanded");
        let menu = |_: &(), _: &ViewCx| menu_button("Arrange", menu([menu_item("By name")])).tooltip("In any order");
        assert_eq!(said((), "Arrange", menu).0, "Menu. In any order");
    }

    #[test]
    fn rows_of_tables_say_what_is_in_them() {
        let h = Harness::new(Some(0), |s: &Option<usize>, _| {
            let name = table_column("Name", |_, i| row((icon(icons::FILE), text(["a.txt", "b.txt"][i]))));
            let size = table_column("Size", |_, i| text(["1 KB", "2 KB"][i]));
            table([name, size], 2).selection(Binding::new(*s, |s: &mut Option<usize>, v, _| *s = v)).el()
        });
        let rows = put_into_words(h.access_tree()).nodes.into_iter().map(|n| n.1).filter(|n| n.role() == Role::Row);
        let names: Vec<_> =
            rows.filter(|n| n.is_selected().is_some()).filter_map(|n| n.label().map(str::to_owned)).collect();
        assert_eq!(names, ["a.txt, 1 KB", "b.txt, 2 KB"]);
    }

    #[test]
    fn only_the_list_with_the_focus_tells_its_selection() {
        let mut h = Harness::new((), |_, _| {
            let list = |name| {
                let items = [1, 2].map(|i| sidebar_item(i, ["one", "two"][i - 1]));
                sidebar([sidebar_section(name, items)], 2).height(150.0)
            };
            column((list("First"), list("Second"))).el()
        });
        let selected = |h: &Harness<()>| {
            let nodes = put_into_words(h.access_tree()).nodes;
            nodes.into_iter().filter(|n| n.1.is_selected() == Some(true)).map(|n| n.0).collect::<Vec<_>>()
        };
        assert_eq!(selected(&h), []);
        h.key(NamedKey::Tab);
        let first = selected(&h);
        h.key(NamedKey::Tab);
        assert!(first.len() == 1 && selected(&h).len() == 1 && first != selected(&h));
    }

    #[test]
    fn an_error_is_not_announced_and_described_at_once() {
        let mut h = Harness::new(String::new(), |_: &String, _| {
            column((text_field(String::new()).label("To").error(Some("Missing")), button("Send"))).el()
        });
        let announced = |h: &Harness<String>| {
            let nodes = put_into_words(h.access_tree()).nodes;
            nodes.into_iter().filter(|n| n.1.live().is_some()).count()
        };
        assert_eq!(announced(&h), 1);
        h.key(NamedKey::Tab);
        assert_eq!(announced(&h), 0);
    }

    #[test]
    fn numbers_stay_numbers_without_digits_that_nobody_sees() {
        let volume =
            |v: &f32, _: &ViewCx| slider(0.0..=1.0, *v).on_change(|v: &mut f32, n, _| *v = n).label("Volume").el();
        assert_eq!(said(0.6, "Volume", volume), (String::new(), Some(0.6)));
        assert_eq!(said(0.62, "Copying", |v: &f32, _| progress_bar(*v).label("Copying").el()).1, Some(62.0));
    }
}
