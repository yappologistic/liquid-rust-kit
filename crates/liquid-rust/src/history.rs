//! Undo and redo for an app's own data.

use std::hash::Hash;

use crate::key_of;

/// How many steps are kept.
const STEPS: usize = 200;

/// Undo and redo for something in an app's state. It keeps copies from before each change, so
/// it suits documents that are cheap to clone; put large parts into an `Rc`.
///
/// Text fields undo typing by themselves, and see `cmd+z` before the app does.
///
/// ```
/// use liquid_rust::*;
///
/// #[derive(Default)]
/// struct App {
///     items: Vec<String>,
///     history: History<Vec<String>>,
/// }
///
/// fn clear(app: &mut App, _: &mut Cx) {
///     app.history.record(&app.items);
///     app.items.clear();
/// }
///
/// fn view(app: &App, _: &ViewCx) -> El<App> {
///     button("Clear")
///         .on_press(clear)
///         .shortcut("cmd+z", |app: &mut App, _| app.history.undo(&mut app.items))
///         .shortcut("cmd+shift+z", |app: &mut App, _| app.history.redo(&mut app.items))
/// }
///
/// let mut h = Harness::new(App { items: vec!["Tea".into()], ..Default::default() }, view);
/// h.click_label("Clear");
/// assert!(h.state.items.is_empty());
/// h.shortcut("cmd+z");
/// assert_eq!(h.state.items, ["Tea"]);
/// ```
#[derive(Clone, Debug)]
pub struct History<T> {
    past: Vec<T>,
    future: Vec<T>,
    /// What the last change was about.
    last: Option<u64>,
}
impl<T> Default for History<T> {
    fn default() -> Self {
        History { past: Vec::new(), future: Vec::new(), last: None }
    }
}
impl<T: Clone> History<T> {
    /// Keeps a copy of `now`. Call this right before each change.
    pub fn record(&mut self, now: &T) {
        self.last = None;
        self.future.clear();
        if self.past.len() == STEPS {
            self.past.remove(0);
        }
        self.past.push(now.clone());
    }
    /// Like [`record`](History::record), but changes in a row that are about the same thing
    /// are undone together. Use it for whatever moves many times on its way, such as a
    /// slider: `history.record_about(("volume", track.id), &app.tracks)`.
    pub fn record_about(&mut self, what: impl Hash, now: &T) {
        let what = Some(key_of(what));
        if self.last != what || !self.future.is_empty() {
            self.record(now);
            self.last = what;
        }
    }
    /// Goes back to before the last change, if there is one.
    pub fn undo(&mut self, now: &mut T) {
        self.last = None;
        if let Some(old) = self.past.pop() {
            self.future.push(std::mem::replace(now, old));
        }
    }
    /// Makes the change again that was undone last.
    pub fn redo(&mut self, now: &mut T) {
        self.last = None;
        if let Some(new) = self.future.pop() {
            self.past.push(std::mem::replace(now, new));
        }
    }
}
impl<T> History<T> {
    /// Whether there is a change to undo, for a button or menu item.
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    /// Whether there is a change to make again.
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    /// Forgets everything, for instance when another document is opened.
    pub fn clear(&mut self) {
        *self = History::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_can_be_undone_and_made_again() {
        let (mut h, mut n) = (History::default(), 0);
        h.undo(&mut n);
        for _ in 0..3 {
            h.record(&n);
            n += 1;
        }
        h.undo(&mut n);
        h.undo(&mut n);
        assert_eq!((n, h.can_undo(), h.can_redo()), (1, true, true));
        h.redo(&mut n);
        assert_eq!(n, 2);
        h.record(&n);
        n = 10;
        assert!(!h.can_redo(), "a new change takes another way");
        h.redo(&mut n);
        assert_eq!(n, 10);
        h.undo(&mut n);
        assert_eq!(n, 2);
        for i in 0..1000 {
            h.record(&i);
        }
        assert_eq!(h.past.len(), STEPS);
        assert_eq!(h.past.last(), Some(&999));
    }

    #[test]
    fn changes_about_the_same_thing_are_undone_together() {
        let (mut h, mut n) = (History::default(), 0);
        for (what, to) in [("a", 1), ("a", 2), ("b", 3), ("b", 4), ("a", 5)] {
            h.record_about(what, &n);
            n = to;
        }
        let mut seen = Vec::new();
        while h.can_undo() {
            h.undo(&mut n);
            seen.push(n);
        }
        assert_eq!(seen, [4, 2, 0]);
        h.redo(&mut n);
        h.record_about("a", &n);
        n = 9;
        h.undo(&mut n);
        assert_eq!(n, 2, "what comes after undoing is a new change");
    }
}
