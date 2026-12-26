//! Which rows are selected, and how the user changes that.

use std::collections::HashSet;
use std::hash::Hash;
use std::ops::Range;

/// A set of selected rows, for lists in which several can be selected.
///
/// It stores ranges, so selecting everything in a list of a million rows is instant.
/// Indices refer to positions, so adjust the selection when the data changes: with
/// [`Selection::map`], [`Reorder::map`], or by clearing it. For data that is sorted,
/// filtered or added to, [`LazyList::selection_by_key`](crate::LazyList::selection_by_key)
/// needs none of that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// In increasing order, never empty and never touching each other.
    ranges: Vec<Range<usize>>,
}

impl Selection {
    /// Nothing selected.
    pub fn new() -> Self {
        Self::default()
    }
    /// All of the first `count` rows.
    pub fn all(count: usize) -> Self {
        let mut s = Self::new();
        s.insert_range(0..count);
        s
    }
    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }
    /// How many rows are selected.
    pub fn len(&self) -> usize {
        self.ranges.iter().map(Range::len).sum()
    }
    /// The first range that ends after `i`.
    fn at(&self, i: usize) -> usize {
        self.ranges.partition_point(|r| r.end <= i)
    }
    /// Whether row `i` is selected.
    pub fn contains(&self, i: usize) -> bool {
        self.ranges.get(self.at(i)).is_some_and(|r| r.start <= i)
    }
    /// The topmost selected row.
    pub fn first(&self) -> Option<usize> {
        self.ranges.first().map(|r| r.start)
    }
    /// The last selected row.
    pub fn last(&self) -> Option<usize> {
        self.ranges.last().map(|r| r.end - 1)
    }
    /// The selected rows from top to bottom.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.ranges.iter().cloned().flatten()
    }
    /// The selected rows as ranges, from top to bottom and never touching.
    pub fn ranges(&self) -> &[Range<usize>] {
        &self.ranges
    }
    /// Selects nothing.
    pub fn clear(&mut self) {
        self.ranges.clear();
    }
    /// Selects row `i` as well.
    pub fn insert(&mut self, i: usize) {
        self.insert_range(i..i + 1);
    }
    /// Row `i` is no longer selected.
    pub fn remove(&mut self, i: usize) {
        self.remove_range(i..i + 1);
    }
    /// Selects row `i`, or no longer if it was.
    pub fn toggle(&mut self, i: usize) {
        if self.contains(i) { self.remove(i) } else { self.insert(i) }
    }
    /// Selects these rows as well.
    pub fn insert_range(&mut self, r: Range<usize>) {
        if r.is_empty() {
            return;
        }
        let a = self.ranges.partition_point(|o| o.end < r.start);
        let b = self.ranges.partition_point(|o| o.start <= r.end);
        let touched = &self.ranges[a..b];
        let start = touched.first().map_or(r.start, |o| o.start.min(r.start));
        let end = touched.last().map_or(r.end, |o| o.end.max(r.end));
        self.ranges.splice(a..b, std::iter::once(start..end));
    }
    /// These rows are no longer selected.
    pub fn remove_range(&mut self, r: Range<usize>) {
        if r.is_empty() {
            return;
        }
        let a = self.at(r.start);
        let b = self.ranges.partition_point(|o| o.start < r.end).max(a);
        let touched = &self.ranges[a..b];
        let left = touched.first().map(|o| o.start..r.start);
        let right = touched.last().map(|o| r.end..o.end);
        let rest: Vec<_> = left.into_iter().chain(right).filter(|o| !o.is_empty()).collect();
        self.ranges.splice(a..b, rest);
    }
    /// The selection after rows have moved. `f` returns the new index of a row, or
    /// `None` if it is gone.
    pub fn map(&self, f: impl FnMut(usize) -> Option<usize>) -> Self {
        self.iter().filter_map(f).collect()
    }
}
impl From<Range<usize>> for Selection {
    fn from(r: Range<usize>) -> Self {
        let mut s = Self::new();
        s.insert_range(r);
        s
    }
}
impl FromIterator<usize> for Selection {
    fn from_iter<I: IntoIterator<Item = usize>>(it: I) -> Self {
        let mut s = Self::new();
        it.into_iter().for_each(|i| s.insert(i));
        s
    }
}

/// App state that can hold what is selected in a list: `Option<usize>` for at most one
/// row, [`Selection`] for any number.
pub trait ListSelection: Clone + 'static {
    /// Whether more than one row can be selected.
    const MULTIPLE: bool;
    /// The positions that are selected.
    fn to_selection(&self) -> Selection;
    /// The value for a new selection.
    fn from_selection(s: &Selection) -> Self;
}
impl ListSelection for Selection {
    const MULTIPLE: bool = true;
    fn to_selection(&self) -> Selection {
        self.clone()
    }
    fn from_selection(s: &Selection) -> Self {
        s.clone()
    }
}
impl ListSelection for Option<usize> {
    const MULTIPLE: bool = false;
    fn to_selection(&self) -> Selection {
        self.iter().copied().collect()
    }
    fn from_selection(s: &Selection) -> Self {
        s.first()
    }
}

/// App state that can hold what is selected by something that stays the same when the data
/// changes, such as an id: `Option<K>` for at most one, `HashSet<K>` for any number. For
/// [`selection_by_key`](crate::LazyList::selection_by_key) and
/// [`Outline::selection`](crate::Outline::selection).
pub trait KeySelection<K>: Clone + 'static {
    /// Whether more than one can be selected.
    const MULTIPLE: bool;
    /// Whether this one is selected.
    fn is_selected(&self, key: &K) -> bool;
    /// How many are selected.
    fn count(&self) -> usize;
    /// The value for a new selection.
    fn from_items(keys: Vec<K>) -> Self;
    /// Adds a key, or removes it if it is already there.
    fn toggle(&mut self, key: K);
}
impl<K: Clone + PartialEq + 'static> KeySelection<K> for Option<K> {
    const MULTIPLE: bool = false;
    fn is_selected(&self, key: &K) -> bool {
        self.as_ref() == Some(key)
    }
    fn count(&self) -> usize {
        self.is_some() as usize
    }
    fn from_items(keys: Vec<K>) -> Self {
        keys.into_iter().next()
    }
    fn toggle(&mut self, key: K) {
        *self = if self.is_selected(&key) { None } else { Some(key) };
    }
}
impl<K: Clone + Eq + Hash + 'static> KeySelection<K> for HashSet<K> {
    const MULTIPLE: bool = true;
    fn is_selected(&self, key: &K) -> bool {
        self.contains(key)
    }
    fn count(&self) -> usize {
        self.len()
    }
    fn from_items(keys: Vec<K>) -> Self {
        keys.into_iter().collect()
    }
    fn toggle(&mut self, key: K) {
        if !self.remove(&key) {
            self.insert(key);
        }
    }
}

/// A row that the user has moved from one place to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reorder {
    /// Its index before.
    pub from: usize,
    /// Its index afterwards.
    pub to: usize,
}
impl Reorder {
    /// Carries out the move.
    pub fn apply<T>(self, items: &mut [T]) {
        let Reorder { from, to } = self;
        if from.max(to) >= items.len() {
            return;
        }
        if from < to {
            items[from..=to].rotate_left(1);
        } else {
            items[to..=from].rotate_right(1);
        }
    }
    /// Where the row at index `i` is afterwards.
    pub fn map(self, i: usize) -> usize {
        let Reorder { from, to } = self;
        match i {
            _ if i == from => to,
            _ if i > from && i <= to => i - 1,
            _ if i < from && i >= to => i + 1,
            _ => i,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_behave_like_a_set() {
        let mut s = Selection::new();
        let mut reference = std::collections::BTreeSet::new();
        // A fixed pseudo-random walk over inserts and removals.
        let mut x = 7usize;
        for step in 0..3000 {
            x = (x * 1103515245 + 12345) % (1 << 31);
            let (a, n) = (x / 64 % 60, x / 4096 % 6);
            if step % 3 == 0 {
                s.remove_range(a..a + n);
                (a..a + n).for_each(|i| {
                    reference.remove(&i);
                });
            } else if step % 3 == 1 {
                s.insert_range(a..a + n);
                reference.extend(a..a + n);
            } else {
                s.toggle(a);
                if !reference.remove(&a) {
                    reference.insert(a);
                }
            }
            assert!(s.iter().eq(reference.iter().copied()), "step {step}: {s:?}");
            assert!(s.ranges.windows(2).all(|w| w[0].end < w[1].start) && s.ranges.iter().all(|r| !r.is_empty()));
            assert_eq!((s.len(), s.contains(a)), (reference.len(), reference.contains(&a)));
        }
        assert_eq!(Selection::all(1_000_000).ranges().len(), 1);
    }

    #[test]
    fn reordering_and_mapping_agree() {
        for (from, to) in [(0, 3), (3, 0), (2, 2), (1, 2), (4, 1)] {
            let r = Reorder { from, to };
            let mut v = [0, 1, 2, 3, 4];
            r.apply(&mut v);
            for i in 0..5 {
                assert_eq!(v[r.map(i)], i, "{r:?}");
            }
        }
        let mut v = [1, 2];
        Reorder { from: 0, to: 9 }.apply(&mut v);
        assert_eq!(v, [1, 2]);
    }
}
