//! Undo and redo. Only the changed text is kept, not copies of the whole document.

use std::ops::Range;

/// Groups are closed after this many seconds without typing.
const PAUSE: f64 = 2.0;
const MAX_STEPS: usize = 1000;
const MAX_BYTES: usize = 16 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Typed or deleted character by character, which groups with its neighbours.
    Typing,
    #[default]
    Single,
}

/// Replaces `removed` with `inserted` at `at`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Edit {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
    /// Selection as anchor and caret, before the edit.
    pub before: (usize, usize),
    pub kind: Kind,
    pub time: f64,
    /// Undone and redone together with the edit before it.
    pub joined: bool,
}

#[derive(Default)]
pub(crate) struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// The next edit starts a new group.
    closed: bool,
}

impl History {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn clear(&mut self) {
        *self = History::default();
    }
    /// Ends the current group, for example because the caret was moved.
    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn record(&mut self, e: Edit) {
        self.redo.clear();
        let open = !std::mem::take(&mut self.closed);
        if open
            && let Some(last) = self.undo.last_mut()
            && merge(last, &e)
        {
            return;
        }
        self.undo.push(e);
        let mut bytes: usize = self.undo.iter().map(|e| e.removed.len() + e.inserted.len()).sum();
        while self.undo.len() > 1 && (self.undo.len() > MAX_STEPS || bytes > MAX_BYTES) {
            let old = self.undo.remove(0);
            bytes -= old.removed.len() + old.inserted.len();
        }
    }

    /// Makes the last edit and the one before it one step.
    pub fn join(&mut self) {
        if let [_, .., last] = &mut self.undo[..] {
            last.joined = true;
        }
    }
    /// Accounts for what the app made of the last edit, such as changing its case or
    /// refusing it, so that undoing leads back to the state before both.
    pub fn amend(&mut self, r: Range<usize>, removed: String, inserted: String) {
        // The edit may have been an undo, whose opposite was made for another text.
        self.redo.clear();
        let Some(last) = self.undo.last_mut() else { return };
        let own = last.at..last.at + last.inserted.len();
        if own.start <= r.start && r.end <= own.end {
            last.inserted.replace_range(r.start - own.start..r.end - own.start, &inserted);
            if last.inserted == last.removed {
                self.undo.pop();
            }
        } else {
            let (time, before) = (last.time, last.before);
            self.undo.push(Edit { at: r.start, removed, inserted, before, time, kind: Kind::Single, joined: true });
        }
    }

    /// Calls `apply` with each replacement to make, and returns the selection to restore.
    pub fn undo(&mut self, mut apply: impl FnMut(Range<usize>, &str)) -> Option<(usize, usize)> {
        let mut sel = None;
        while let Some(e) = self.undo.pop() {
            apply(e.at..e.at + e.inserted.len(), &e.removed);
            sel = Some(e.before);
            let joined = e.joined;
            self.redo.push(e);
            if !joined {
                break;
            }
        }
        self.closed = true;
        sel
    }
    pub fn redo(&mut self, mut apply: impl FnMut(Range<usize>, &str)) -> Option<(usize, usize)> {
        let mut sel = None;
        while let Some(e) = self.redo.pop() {
            apply(e.at..e.at + e.removed.len(), &e.inserted);
            let end = e.at + e.inserted.len();
            sel = Some((end, end));
            self.undo.push(e);
            if !self.redo.last().is_some_and(|e| e.joined) {
                break;
            }
        }
        self.closed = true;
        sel
    }
}

fn merge(last: &mut Edit, e: &Edit) -> bool {
    if last.kind != Kind::Typing || e.kind != Kind::Typing || last.joined || e.time - last.time > PAUSE {
        return false;
    }
    if e.removed.is_empty() && e.at == last.at + last.inserted.len() && !last.inserted.is_empty() {
        // A group is a word with the space that follows it.
        let word = e.inserted.starts_with(|c: char| !c.is_whitespace());
        if word && last.inserted.ends_with(char::is_whitespace) {
            return false;
        }
        last.inserted.push_str(&e.inserted);
    } else if e.inserted.is_empty() && last.inserted.is_empty() && e.at + e.removed.len() == last.at {
        last.removed.insert_str(0, &e.removed);
        last.at = e.at;
    } else if e.inserted.is_empty() && last.inserted.is_empty() && e.at == last.at {
        last.removed.push_str(&e.removed);
    } else {
        return false;
    }
    last.time = e.time;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(at: usize, s: &str, time: f64) -> Edit {
        Edit { at, inserted: s.into(), before: (at, at), kind: Kind::Typing, time, ..Default::default() }
    }
    fn undo(h: &mut History, text: &mut String) {
        h.undo(|r, s| text.replace_range(r, s));
    }

    #[test]
    fn typing_groups_into_words() {
        let (mut h, mut text) = (History::default(), String::new());
        for (i, c) in "one two".chars().enumerate() {
            h.record(typed(i, &c.to_string(), 0.0));
            text.push(c);
        }
        undo(&mut h, &mut text);
        assert_eq!(text, "one ");
        h.redo(|r, s| text.replace_range(r, s));
        assert_eq!(text, "one two");
        // A pause starts a new group.
        h.record(typed(7, "x", 0.0));
        h.record(typed(8, "y", 9.0));
        text.push_str("xy");
        undo(&mut h, &mut text);
        assert_eq!(text, "one twox");
    }

    #[test]
    fn amended_edits_undo_in_one_step() {
        // The app turns "a" into "A".
        let (mut h, mut text) = (History::default(), String::from("A"));
        h.record(typed(0, "a", 0.0));
        h.amend(0..1, "a".into(), "A".into());
        undo(&mut h, &mut text);
        assert_eq!(text, "");
        // The app refuses the edit, so there is nothing to undo.
        let mut h = History::default();
        h.record(typed(3, "x", 0.0));
        h.amend(3..4, "x".into(), String::new());
        assert!(!h.can_undo());
        // The app changes something elsewhere.
        let (mut h, mut text) = (History::default(), String::from("[ab]"));
        h.record(typed(1, "b", 0.0));
        h.amend(0..2, "ab".into(), "[ab]".into());
        undo(&mut h, &mut text);
        assert_eq!(text, "a");
    }
}
