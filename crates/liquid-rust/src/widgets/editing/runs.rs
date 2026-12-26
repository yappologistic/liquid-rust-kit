//! Text the way assistive technology wants it: cut into runs, each a piece of one line
//! that is written in one direction, with the place of every character in it.

use super::document::Parley;
use crate::{Rect, rect};

/// Characters in a run are counted in single bytes.
const LONGEST: usize = u8::MAX as usize;

pub(crate) struct Run {
    pub text: String,
    /// Bytes of each character in `text`.
    pub lengths: Vec<u8>,
    /// Characters that start a word.
    pub words: Vec<u8>,
    /// Where the characters are in the layout, in bytes, with the end of the last one.
    pub stops: Vec<usize>,
    /// Relative to the paragraph.
    pub rect: Rect,
    /// Where characters start, and how wide they are, from the side where the run starts.
    pub places: Vec<f32>,
    pub widths: Vec<f32>,
    pub rtl: bool,
    /// Goes on with the line of the run before it.
    pub joined: bool,
    /// Ends with a line break.
    pub broken: bool,
}

struct Unit {
    start: usize,
    end: usize,
    x: f32,
    w: f32,
    rtl: bool,
    word: bool,
    newline: bool,
}

/// Cuts a laid out paragraph into runs. `shown` is the text of the layout and `end` the
/// line break after it. A `secret` turns into bullets.
pub(crate) fn runs(l: &Parley, shown: &str, end: &str, secret: bool) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for line in l.lines() {
        let m = line.metrics();
        let (top, h) = (m.block_min_coord, m.block_max_coord - m.block_min_coord);
        let mut x = m.offset + m.inline_min_coord;
        let left = x;
        let mut units: Vec<Unit> = Vec::new();
        for c in line.runs().flat_map(|r| r.visual_clusters()) {
            let (r, w) = (c.text_range(), c.advance());
            let newline = c.is_hard_line_break();
            let word = c.is_word_boundary() && !c.is_space_or_nbsp() && !newline;
            let u = Unit { start: r.start, end: r.end, x, w, rtl: c.is_rtl(), word, newline };
            x += w;
            if r.len() <= LONGEST {
                units.push(u);
                continue;
            }
            // A letter under a tower of accents.
            for (i, ch) in shown[r.clone()].char_indices() {
                let (start, w) = (r.start + i, if i == 0 { w } else { 0.0 });
                units.push(Unit { start, end: start + ch.len_utf8(), w, word: word && i == 0, ..u });
            }
        }
        units.sort_by_key(|u| u.start);
        let mut rest = &units[..];
        let mut joined = false;
        while !rest.is_empty() || !joined {
            let rtl = rest.first().map_or(l.is_rtl(), |u| u.rtl);
            let n = rest.iter().take(LONGEST).take_while(|u| u.rtl == rtl || u.newline).count();
            let part;
            (part, rest) = rest.split_at(n);
            out.push(run(part, shown, secret, rtl, joined, line.text_range().start, (left, top, h)));
            joined = true;
        }
    }
    if let Some(last) = out.last_mut().filter(|_| !end.is_empty()) {
        if last.lengths.len() == LONGEST {
            let r = last.rect;
            let x = if last.rtl { r.x } else { r.right() };
            let (rtl, at) = (last.rtl, last.stops.last().copied().unwrap_or(0));
            out.push(run(&[], shown, secret, rtl, true, at, (x, r.y, r.h)));
        }
        if let Some(last) = out.last_mut() {
            last.text.push_str(end);
            last.lengths.push(end.len() as u8);
            last.stops.push(last.stops.last().copied().unwrap_or(0) + end.len());
            last.places.push(last.rect.w);
            last.widths.push(0.0);
            last.broken = true;
        }
    }
    out
}

fn run(
    units: &[Unit],
    shown: &str,
    secret: bool,
    rtl: bool,
    joined: bool,
    start: usize,
    (left, top, h): (f32, f32, f32),
) -> Run {
    let x0 = units.iter().map(|u| u.x).reduce(f32::min).unwrap_or(left);
    let x1 = units.iter().map(|u| u.x + u.w).reduce(f32::max).unwrap_or(left);
    let mut r = Run {
        text: String::new(),
        lengths: Vec::with_capacity(units.len() + 1),
        words: Vec::new(),
        stops: Vec::with_capacity(units.len() + 2),
        rect: rect(x0, top, x1 - x0, h),
        places: Vec::with_capacity(units.len() + 1),
        widths: Vec::with_capacity(units.len() + 1),
        rtl,
        joined,
        broken: units.last().is_some_and(|u| u.newline),
    };
    r.stops.push(units.first().map_or(start, |u| u.start));
    for (i, u) in units.iter().enumerate() {
        r.stops.push(u.end);
        if secret {
            // Even the widths could tell what it says, if it is shown in clear.
            let w = r.rect.w / units.len() as f32;
            r.text.push('•');
            r.lengths.push('•'.len_utf8() as u8);
            r.places.push(w * i as f32);
            r.widths.push(w);
            continue;
        }
        r.text.push_str(&shown[u.start..u.end]);
        r.lengths.push((u.end - u.start) as u8);
        r.places.push(if rtl { x1 - u.x - u.w } else { u.x - x0 });
        r.widths.push(u.w);
        if u.word {
            r.words.push(i as u8);
        }
    }
    r
}
