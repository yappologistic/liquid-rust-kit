//! Row heights that are only known for rows that have been on screen.

const BLOCK: usize = 1024;

/// Maps between row indices and positions. Rows that have not been measured count with
/// an estimate, normally the average of those that have.
///
/// Sums are kept per block of rows, so a lookup among a million rows visits about a
/// thousand blocks, and blocks nobody has looked at take no memory.
pub(crate) struct Heights {
    n: usize,
    estimate: f32,
    /// The estimate was given by the app and does not follow the average.
    fixed: bool,
    blocks: Vec<Block>,
    sum: f64,
    known: usize,
}

#[derive(Default)]
struct Block {
    /// `NaN` marks rows that have not been measured.
    rows: Option<Box<[f32; BLOCK]>>,
    sum: f64,
    known: u32,
}

impl Default for Heights {
    fn default() -> Self {
        Heights { n: 0, estimate: 44.0, fixed: false, blocks: Vec::new(), sum: 0.0, known: 0 }
    }
}

impl Heights {
    pub fn len(&self) -> usize {
        self.n
    }
    pub fn set_estimate(&mut self, e: Option<f32>) {
        self.fixed = e.is_some();
        if let Some(e) = e.filter(|e| e.is_finite()) {
            self.estimate = e.clamp(1.0, 1.0e9);
        }
    }
    /// Forgets all measurements but keeps the estimate, which is still a good guess.
    pub fn reset(&mut self, n: usize) {
        (self.n, self.sum, self.known) = (n, 0.0, 0);
        self.blocks.clear();
        self.blocks.resize_with(n.div_ceil(BLOCK), Block::default);
    }
    /// Adds rows at the end or removes them from there.
    pub fn resize(&mut self, n: usize) {
        if n < self.n {
            for i in n..self.n.min(n.next_multiple_of(BLOCK)) {
                self.put(i, f32::NAN);
            }
            for b in self.blocks.drain(n.div_ceil(BLOCK)..) {
                self.sum -= b.sum;
                self.known -= b.known as usize;
            }
        }
        self.n = n;
        self.blocks.resize_with(n.div_ceil(BLOCK), Block::default);
    }
    fn put(&mut self, i: usize, h: f32) {
        let b = &mut self.blocks[i / BLOCK];
        if b.rows.is_none() && h.is_nan() {
            return;
        }
        let slot = &mut b.rows.get_or_insert_with(|| Box::new([f32::NAN; BLOCK]))[i % BLOCK];
        let old = std::mem::replace(slot, h);
        if !old.is_nan() {
            b.sum -= old as f64;
            self.sum -= old as f64;
            b.known -= 1;
            self.known -= 1;
        }
        if !h.is_nan() {
            b.sum += h as f64;
            self.sum += h as f64;
            b.known += 1;
            self.known += 1;
        }
    }
    pub fn set(&mut self, i: usize, h: f32) {
        // Next to one of even more, sums would lose the height of all others.
        self.put(i, if h.is_finite() { h.clamp(0.0, 1.0e9) } else { self.estimate });
    }
    /// Lets the estimate follow what has been measured so far.
    pub fn update_estimate(&mut self) {
        if !self.fixed && self.known > 0 {
            // Rows without any height must not make an endless number of rows visible.
            self.estimate = ((self.sum / self.known as f64) as f32).max(1.0);
        }
    }
    fn block_height(&self, b: usize) -> f64 {
        let rows = BLOCK.min(self.n - b * BLOCK);
        self.blocks[b].sum + (rows - self.blocks[b].known as usize) as f64 * self.estimate as f64
    }
    pub fn get(&self, i: usize) -> f32 {
        let h = self.blocks[i / BLOCK].rows.as_ref().map_or(f32::NAN, |r| r[i % BLOCK]);
        if h.is_nan() { self.estimate } else { h }
    }
    pub fn total(&self) -> f64 {
        self.sum + (self.n - self.known) as f64 * self.estimate as f64
    }
    /// Distance from the top of the first row to that of row `i`.
    pub fn top(&self, i: usize) -> f64 {
        let i = i.min(self.n);
        let b = i / BLOCK;
        let before: f64 = (0..b).map(|b| self.block_height(b)).sum();
        // Added up as in `index_at`, so that both agree to the last bit.
        (b * BLOCK..i).fold(before, |top, i| top + self.get(i) as f64)
    }
    /// The row at position `y`; the first or last one if it is outside.
    pub fn index_at(&self, y: f64) -> usize {
        let mut top = 0.0;
        for b in 0..self.blocks.len() {
            let h = self.block_height(b);
            if top + h > y {
                for i in b * BLOCK..((b + 1) * BLOCK).min(self.n) {
                    top += self.get(i) as f64;
                    if top > y {
                        return i;
                    }
                }
            }
            top += h;
        }
        self.n.saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_of_absurd_height_does_not_disturb_the_others() {
        let mut h = Heights::default();
        h.reset(100);
        (0..100).for_each(|i| h.set(i, 10.5));
        h.set(5, f32::MAX);
        h.set(5, 10.5);
        assert_eq!(h.total(), 1050.0);
    }

    #[test]
    fn positions_and_rows_match_each_other() {
        let mut h = Heights::default();
        h.reset(5000);
        h.set_estimate(Some(10.0));
        for i in (0..5000).step_by(7) {
            h.set(i, (i % 13) as f32);
        }
        let mut top = 0.0;
        for i in 0..5000 {
            assert!((h.top(i) - top).abs() < 1.0e-6);
            if h.get(i) > 0.0 {
                assert_eq!(h.index_at(top), i);
                assert_eq!(h.index_at(top + h.get(i) as f64 - 0.01), i);
            }
            top += h.get(i) as f64;
        }
        assert!((h.total() - top).abs() < 1.0e-6);
        assert_eq!((h.index_at(-5.0), h.index_at(1.0e9)), (0, 4999));
    }

    #[test]
    fn resizing_forgets_only_what_is_gone() {
        let mut h = Heights::default();
        h.reset(3000);
        h.set_estimate(Some(1.0));
        h.set(5, 11.0);
        h.set(1500, 101.0);
        h.set(2900, 1001.0);
        h.resize(1501);
        assert_eq!(h.total(), 1501.0 + 10.0 + 100.0);
        h.resize(1500);
        h.resize(3000);
        assert_eq!(h.total(), 3010.0);
        h.set(0, f32::NAN);
        assert_eq!(h.get(0), 1.0);
        h.reset(0);
        assert_eq!((h.total(), h.index_at(3.0), h.top(9)), (0.0, 0, 0.0));
    }
}
