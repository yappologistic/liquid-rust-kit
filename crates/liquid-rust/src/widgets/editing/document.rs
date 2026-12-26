//! Text split into paragraphs that are laid out one by one, so that the cost of typing
//! depends on the paragraph and not on the size of the text.
//!
//! Heights of paragraphs that were never on screen are estimates. They become exact as
//! soon as something needs to know.
//!
//! A paragraph that is very long, such as a file without line breaks, is laid out in pieces.
//! Each starts on a line of its own, which hardly shows among a hundred others.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use super::runs::{Run, runs};
use crate::parley::editing::{Cursor, Selection};
use crate::parley::layout::{Affinity, Cluster};
use crate::{
    LayoutDirection, Point, Rect, TextAlign, TextBrush, TextLayout, TextOptions, TextSpan, TextStyle, TextSystem, pt,
    rect,
};

pub(crate) type Parley = crate::parley::Layout<TextBrush>;

/// Layouts to keep around. Scrolling through a huge text must not hold on to all of it.
const KEEP: usize = 512;
/// Bytes in a piece of a very long paragraph. Laying out more takes longer than a key press
/// may.
const PIECE: usize = 10_000;
/// A piece that has become shorter than this joins the next one.
const SHORT: usize = 1_000;
const BULLET: char = '•';
/// Bytes of the character that stands for text that was cut off.
const ELLIPSIS: usize = '…'.len_utf8();

/// A place between two characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Caret {
    /// Byte offset in the text.
    pub at: usize,
    /// Belongs to the character before it. Where a line wraps, this is the difference
    /// between the end of one line and the start of the next.
    pub upstream: bool,
}
impl Caret {
    pub fn new(at: usize) -> Self {
        Caret { at, upstream: false }
    }
}

/// Everything about the presentation that affects layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub style: TextStyle,
    /// Wraps at this width.
    pub wrap: Option<f32>,
    pub align: TextAlign,
    /// Where empty paragraphs and those without letters start.
    pub direction: LayoutDirection,
    /// Shows bullets instead of the text.
    pub masked: bool,
    /// Shows everything on one line, including line breaks.
    pub single_line: bool,
    /// Lays out the whole text in one piece and without any changes, exactly like a
    /// [`Text`](crate::Text) does.
    pub verbatim: bool,
    /// Only for verbatim text. For what is being edited there is `set_spans`.
    pub spans: Vec<TextSpan>,
    pub max_lines: Option<usize>,
    pub balance: bool,
}

impl Look {
    pub fn verbatim() -> Self {
        Look { verbatim: true, single_line: true, ..Default::default() }
    }
}

/// Text from an input method that is not part of the document yet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Preedit {
    pub text: String,
    /// The part being converted, or the caret if empty.
    pub active: Range<usize>,
    pub at: usize,
}

struct Para {
    /// Stays the same while the text is edited.
    serial: u64,
    start: usize,
    /// Without the line break.
    len: usize,
    /// Length of the line break: 0, 1 or 2. Only the last paragraph has none, and pieces that
    /// the next one goes on with.
    brk: usize,
    y: f32,
    h: f32,
    exact: bool,
    layout: Option<Arc<TextLayout>>,
    /// Styles within the paragraph, by offsets from its start.
    spans: Vec<TextSpan>,
    /// Made when assistive technology asks.
    runs: OnceCell<Rc<[Run]>>,
}
impl Para {
    fn new(start: usize, len: usize, brk: usize) -> Self {
        let runs = OnceCell::new();
        Para { serial: 0, start, len, brk, y: 0.0, h: 0.0, exact: false, layout: None, spans: Vec::new(), runs }
    }
    fn end(&self) -> usize {
        self.start + self.len
    }
}

pub(crate) struct Document {
    text: String,
    paras: Vec<Para>,
    look: Look,
    preedit: Option<Preedit>,
    /// Offsets between the user-perceived characters of a masked text.
    mask: OnceCell<Vec<usize>>,
    /// Some paragraphs may have spans.
    styled: bool,
    /// Number of layouts held.
    live: usize,
    /// The serial number for the next paragraph.
    next: u64,
}
impl Default for Document {
    fn default() -> Self {
        Document {
            text: String::new(),
            paras: vec![Para::new(0, 0, 0)],
            look: Look::default(),
            preedit: None,
            mask: OnceCell::new(),
            styled: false,
            live: 0,
            next: 1,
        }
    }
}

impl Document {
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn end(&self) -> usize {
        self.text.len()
    }
    pub fn para_count(&self) -> usize {
        self.paras.len()
    }
    /// Index of the paragraph that contains the offset, or of a piece of one, as with all of
    /// these functions.
    pub fn para_at(&self, at: usize) -> usize {
        self.paras.partition_point(|p| p.start <= at).saturating_sub(1)
    }
    /// Where the caret is drawn, which is at the end of a piece if it belongs there.
    pub fn para_of(&self, c: Caret) -> usize {
        let i = self.para_at(c.at);
        let composing = self.preedit.as_ref().is_some_and(|p| p.at == c.at);
        i - (c.upstream && !composing && self.goes_on(i, c.at)) as usize
    }
    /// The paragraph's text range, without its line break.
    pub fn para_range(&self, i: usize) -> Range<usize> {
        self.paras[i].start..self.paras[i].end()
    }
    /// Whether the piece `i` begins at `at`, in the middle of a paragraph.
    fn goes_on(&self, i: usize, at: usize) -> bool {
        i > 0 && self.paras[i].start == at && self.paras[i - 1].brk == 0
    }
    /// Whether the paragraph goes on with the next piece.
    fn is_piece(&self, i: usize) -> bool {
        self.paras[i].brk == 0 && i + 1 < self.paras.len()
    }
    /// The range between two line breaks around an offset.
    pub fn whole_para(&self, at: usize) -> Range<usize> {
        let (mut a, mut b) = (self.para_at(at), self.para_at(at));
        while a > 0 && self.is_piece(a - 1) {
            a -= 1;
        }
        while self.is_piece(b) {
            b += 1;
        }
        self.paras[a].start..self.paras[b].end()
    }
    pub fn para_y(&self, i: usize) -> f32 {
        self.paras[i].y
    }
    pub fn height(&self) -> f32 {
        self.paras.last().map_or(0.0, |p| p.y + p.h)
    }
    pub fn line_height(&self) -> f32 {
        self.look.style.size * self.look.style.line_height
    }

    // ---- content -------------------------------------------------------------

    pub fn set_look(&mut self, look: Look) {
        if self.look == look {
            return;
        }
        if self.look.single_line != look.single_line {
            self.paras.clear();
            split(&self.text, 0, look.single_line, &mut self.paras);
            number(&mut self.paras, &mut self.next);
        }
        self.look = look;
        for p in &mut self.paras {
            (p.layout, p.h, p.exact) = (None, 0.0, false);
            p.runs.take();
        }
        self.mask.take();
        self.live = 0;
        self.stack_from(0);
    }

    /// Styles parts of the text, in order. Only the paragraphs in which something is different
    /// now are laid out again.
    pub fn set_spans(&mut self, spans: &[TextSpan]) {
        let styled = !spans.is_empty();
        // Most texts have none, and may be long.
        if !std::mem::replace(&mut self.styled, styled) && !styled {
            return;
        }
        let (mut from, mut changed) = (0, None);
        for (i, p) in self.paras.iter_mut().enumerate() {
            from += spans[from..].iter().take_while(|s| s.range.end <= p.start).count();
            let within = |s: &TextSpan| {
                let (a, b) = (s.range.start.max(p.start), s.range.end.min(p.end()));
                (a < b).then(|| TextSpan { range: a - p.start..b - p.start, ..s.clone() })
            };
            let own = spans[from..].iter().take_while(|s| s.range.start < p.end()).filter_map(within);
            if !own.clone().eq(p.spans.iter().cloned()) {
                p.spans = own.collect();
                (p.layout, p.exact) = (None, false);
                p.runs.take();
                changed = changed.or(Some(i));
            }
        }
        if let Some(i) = changed {
            self.stack_from(i);
        }
    }

    /// Replaces a range, which must lie on character boundaries.
    pub fn replace(&mut self, r: Range<usize>, new: &str) {
        let (mut a, mut b) = (self.para_at(r.start), self.para_at(r.end));
        self.text.replace_range(r.clone(), new);
        let end = |me: &Self, b: usize| me.paras[b].end() + me.paras[b].brk - r.len() + new.len();
        // What is left of a piece may be too little for one.
        if self.is_piece(b) && end(self, b) - self.paras[a].start < SHORT {
            b += 1;
        }
        if end(self, b) - self.paras[a].start < SHORT && self.goes_on(a, self.paras[a].start) {
            a -= 1;
        }
        let from = self.paras[a].start;
        let text = &self.text[from..end(self, b)];
        let mut fresh = Vec::new();
        split(text, from, self.look.single_line, &mut fresh);
        // What `split` adds after a final line break is the paragraph that follows.
        if b + 1 < self.paras.len() && text.ends_with('\n') {
            fresh.pop();
        }
        // Keep the old height until layout, which stops what follows from jumping.
        number(&mut fresh, &mut self.next);
        if let Some(p) = fresh.first_mut() {
            (p.h, p.serial) = (self.paras[a].h, self.paras[a].serial);
        }
        let n = fresh.len();
        self.paras.splice(a..=b, fresh);
        for p in &mut self.paras[a + n..] {
            p.start = p.start - r.len() + new.len();
        }
        self.mask.take();
        self.stack_from(a);
    }

    pub fn preedit(&self) -> Option<&Preedit> {
        self.preedit.as_ref()
    }
    pub fn set_preedit(&mut self, p: Option<Preedit>) {
        if self.preedit != p {
            for at in [&self.preedit, &p].into_iter().flatten().map(|p| p.at).collect::<Vec<_>>() {
                let i = self.para_at(at);
                (self.paras[i].layout, self.paras[i].exact) = (None, false);
                self.paras[i].runs.take();
            }
            self.preedit = p;
        }
    }

    /// Recomputes positions from paragraph `i` on and fills in missing heights.
    fn stack_from(&mut self, i: usize) {
        let line = self.line_height();
        let per_line = self.look.wrap.map(|w| (w / (self.look.style.size * 0.5).max(0.1)).max(1.0));
        let mut y = i.checked_sub(1).map_or(0.0, |i| self.paras[i].y + self.paras[i].h);
        for p in &mut self.paras[i..] {
            if p.h == 0.0 {
                p.h = line * per_line.map_or(1.0, |n| (p.len as f32 / n).ceil().max(1.0));
            }
            p.y = y;
            y += p.h;
        }
    }

    // ---- layout --------------------------------------------------------------

    pub fn layout(&mut self, sys: &mut TextSystem, i: usize) -> Arc<TextLayout> {
        let h = self.paras[i].h;
        let l = self.layout_unstacked(sys, i);
        if self.paras[i].h != h {
            self.stack_from(i + 1);
        }
        l
    }
    /// Like `layout`, but leaves it to the caller to move what follows.
    fn layout_unstacked(&mut self, sys: &mut TextSystem, i: usize) -> Arc<TextLayout> {
        if let Some(l) = &self.paras[i].layout {
            return l.clone();
        }
        let l = self.shape(sys, i);
        let p = &mut self.paras[i];
        (p.layout, p.h, p.exact) = (Some(l.clone()), l.size().h, true);
        self.live += 1;
        l
    }
    /// Makes the height of everything above `y` exact.
    pub fn measure_to(&mut self, sys: &mut TextSystem, y: f32) {
        let (mut top, mut first) = (0.0, None);
        for i in 0..self.paras.len() {
            if top > y {
                break;
            }
            if !self.paras[i].exact {
                self.layout_unstacked(sys, i);
                self.trim(i..i + 1);
                first = first.or(Some(i));
            }
            top += self.paras[i].h;
        }
        if let Some(i) = first {
            self.stack_from(i);
        }
    }
    /// Drops layouts outside `keep` once there are many. Their heights stay known.
    pub fn trim(&mut self, keep: Range<usize>) {
        if self.live > KEEP {
            self.live = 0;
            for (i, p) in self.paras.iter_mut().enumerate() {
                if keep.contains(&i) {
                    self.live += p.layout.is_some() as usize;
                } else {
                    p.layout = None;
                    p.runs.take();
                }
            }
        }
    }

    fn shape(&self, sys: &mut TextSystem, i: usize) -> Arc<TextLayout> {
        let r = self.para_range(i);
        let style = &self.look.style;
        let look = &self.look;
        let opts = TextOptions {
            max_width: look.wrap,
            align: look.align,
            max_lines: look.max_lines,
            direction: (look.verbatim || look.wrap.is_some()).then_some(look.direction),
            natural: !look.verbatim,
            balance: look.balance,
            ..Default::default()
        };
        if self.look.verbatim {
            return sys.layout_rich(&self.text, style, &self.look.spans, opts);
        }
        if self.look.masked {
            let mask = self.mask.get_or_init(|| characters(sys, &self.text));
            let bullets: String = std::iter::repeat_n(BULLET, mask.len() - 1).collect();
            return sys.layout(&bullets, style, opts);
        }
        let mut shown = self.shown(i);
        let mut spans = self.paras[i].spans.clone();
        if let Some(p) = self.preedit.as_ref().filter(|p| self.para_at(p.at) == i) {
            let (at, n) = (p.at - r.start, p.text.len());
            for s in &mut spans {
                s.range.start += if s.range.start >= at { n } else { 0 };
                s.range.end += if s.range.end >= at { n } else { 0 };
            }
            let around = spans.iter().rfind(|s| s.range.contains(&at)).map_or(style, |s| &s.style);
            let style = TextStyle { underline: true, ..around.clone() };
            spans.push(TextSpan { range: at..at + p.text.len(), style, color: None });
        }
        if shown.contains(is_break_or_control) {
            // Fonts have no width for tabs, so stretch a space instead.
            let space = sys.layout(" ", style, TextOptions::default()).parley().full_width();
            let tab = TextStyle { tracking: style.tracking + space * 3.0, ..style.clone() };
            for (at, _) in shown.match_indices('\t') {
                spans.push(TextSpan { range: at..at + 1, style: tab.clone(), color: None });
            }
            shown = shown.chars().map(visible).collect::<String>().into();
        }
        sys.layout_rich(&shown, style, &spans, opts)
    }

    /// The text of a paragraph together with what is being composed in it.
    fn shown(&self, i: usize) -> Cow<'_, str> {
        let r = self.para_range(i);
        let mut shown = Cow::Borrowed(&self.text[r.clone()]);
        if let Some(p) = self.preedit.as_ref().filter(|p| self.para_at(p.at) == i) {
            shown.to_mut().insert_str(p.at - r.start, &p.text);
        }
        shown
    }
    fn mask(&self) -> &[usize] {
        self.mask.get().map_or(&[], |m| m)
    }
    /// Where the text goes on behind an ellipsis.
    fn cut(&self) -> Option<usize> {
        let l = self.paras[0].layout.as_ref().filter(|l| self.look.verbatim && l.is_truncated())?;
        l.parley().text_len().checked_sub(ELLIPSIS)
    }
    /// Converts an offset in the text to one in the layout of its paragraph.
    pub fn to_layout(&self, i: usize, at: usize) -> usize {
        let k = at - self.paras[i].start;
        if self.look.masked {
            return self.mask().partition_point(|m| *m < at) * BULLET.len_utf8();
        }
        if let Some(cut) = self.cut().filter(|c| k > *c) {
            return cut + ELLIPSIS;
        }
        match &self.preedit {
            Some(p) if p.at == at && self.para_at(at) == i => k + p.active.end,
            Some(p) if p.at < at && self.para_at(p.at) == i => k + p.text.len(),
            _ => k,
        }
    }
    pub fn position_in_text(&self, i: usize, k: usize) -> usize {
        let start = self.paras[i].start;
        if self.look.masked {
            return self.mask().get(k / BULLET.len_utf8()).copied().unwrap_or(self.text.len());
        }
        if self.cut().is_some_and(|c| k > c) {
            // Whoever selects the ellipsis wants what it stands for.
            return self.text.len();
        }
        match &self.preedit {
            Some(p) if self.para_at(p.at) == i => {
                let at = p.at - start;
                start + if k <= at { k } else { at.max(k.saturating_sub(p.text.len())) }
            }
            _ => start + k,
        }
    }
    fn cursor(&self, i: usize, l: &Parley, c: Caret) -> Cursor {
        let a = if c.upstream { Affinity::Upstream } else { Affinity::Downstream };
        Cursor::from_byte_index(l, self.to_layout(i, c.at), a)
    }
    fn caret(&self, i: usize, c: Cursor) -> Caret {
        let at = self.position_in_text(i, c.index());
        // The end of a piece is also the start of the next one.
        let end = self.is_piece(i) && at == self.paras[i].end();
        Caret { at, upstream: end || c.affinity() == Affinity::Upstream }
    }

    // ---- accessibility ---------------------------------------------------------

    /// What identifies a paragraph while others come and go.
    pub fn serial(&self, i: usize) -> u64 {
        self.paras[i].serial
    }
    /// The paragraph as assistive technology reads it. Costs nothing for paragraphs that
    /// did not change since the last time. A `secret` gives away only its length.
    pub fn runs(&self, sys: &mut TextSystem, i: usize, secret: bool) -> Rc<[Run]> {
        let p = &self.paras[i];
        let make = || {
            let l = p.layout.clone().unwrap_or_else(|| self.shape(sys, i));
            let end = &self.text[p.end()..p.end() + p.brk];
            let mut shown = self.shown(i);
            if l.is_truncated() {
                let cut = l.parley().text_len().saturating_sub(ELLIPSIS).min(shown.len());
                shown = format!("{}…", &shown[..cut]).into();
            }
            runs(l.parley(), &shown, end, secret).into()
        };
        p.runs.get_or_init(make).clone()
    }
    /// The run that `is` recognises by its paragraph and place, among those made so far.
    pub fn find_run(&self, is: impl Fn(u64, usize) -> bool) -> Option<(usize, Rc<[Run]>, usize)> {
        self.paras.iter().enumerate().find_map(|(i, p)| {
            let runs = p.runs.get()?;
            let k = (0..runs.len()).find(|k| is(p.serial, *k))?;
            Some((i, runs.clone(), k))
        })
    }

    // ---- geometry ------------------------------------------------------------

    /// The line box at the caret, without a width.
    pub fn caret_rect(&mut self, sys: &mut TextSystem, c: Caret) -> Rect {
        let i = self.para_of(c);
        let l = self.layout(sys, i);
        let b = self.cursor(i, l.parley(), c).geometry(l.parley(), 0.0);
        let mut x = b.x0 as f32;
        if let Some(w) = self.look.wrap {
            // Spaces may hang over the end of a wrapped line.
            x = x.clamp(0.0, w.max(0.0));
        }
        rect(x, self.paras[i].y + b.y0 as f32, 0.0, (b.y1 - b.y0) as f32)
    }
    /// Whether the paragraph at a position runs from right to left.
    pub fn is_rtl(&mut self, sys: &mut TextSystem, at: usize) -> bool {
        let i = self.para_at(at);
        self.layout(sys, i).parley().is_rtl()
    }
    /// Index of the paragraph at a height.
    pub fn para_at_y(&self, y: f32) -> usize {
        self.paras.partition_point(|p| p.y <= y).saturating_sub(1)
    }
    /// Paragraph and position in it for a point, kept inside the paragraph.
    fn locate(&mut self, sys: &mut TextSystem, p: Point) -> (usize, Arc<TextLayout>, Point) {
        let i = self.para_at_y(p.y);
        let l = self.layout(sys, i);
        let y = (p.y - self.paras[i].y).clamp(0.5, (l.size().h - 0.5).max(0.5));
        (i, l, pt(p.x, y))
    }
    /// The caret position closest to a point.
    pub fn hit(&mut self, sys: &mut TextSystem, p: Point) -> Caret {
        let (i, l, p) = self.locate(sys, p);
        let c = Cursor::from_point(l.parley(), p.x, p.y);
        // Snaps to whole characters, which ligatures and the like do not guarantee.
        self.caret(i, c.refresh(l.parley()))
    }
    /// The word, or the space between words, at a point.
    pub fn word_at(&mut self, sys: &mut TextSystem, p: Point) -> Range<usize> {
        let (i, l, p) = self.locate(sys, p);
        if self.look.masked {
            return 0..self.end();
        }
        let Some((mut hit, _)) = Cluster::from_point(l.parley(), p.x, p.y) else {
            return self.para_range(i);
        };
        if hit.is_hard_line_break() {
            // Behind the end of a line, which only verbatim text can contain.
            let before = hit.previous_logical().filter(|c| !c.is_hard_line_break());
            let Some(c) = before else {
                let at = self.position_in_text(i, hit.text_range().start);
                return at..at;
            };
            hit = c;
        }
        let mut from = hit;
        while let Some(c) = from.previous_logical().filter(|_| !from.is_word_boundary()) {
            from = c;
        }
        let mut to = hit;
        while let Some(c) = to.next_logical().filter(|c| !c.is_word_boundary()) {
            to = c;
        }
        self.position_in_text(i, from.text_range().start)..self.position_in_text(i, to.text_range().end)
    }

    /// The paragraph at a point, with its line break.
    pub fn paragraph_at(&mut self, sys: &mut TextSystem, p: Point) -> Range<usize> {
        if !self.look.verbatim {
            let r = self.whole_para(self.paras[self.para_at_y(p.y)].start);
            return r.start..r.end + self.paras[self.para_at(r.end)].brk;
        }
        let at = self.hit(sys, p).at;
        let start = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        start..self.text[at..].find('\n').map_or(self.end(), |i| at + i + 1)
    }

    /// Calls `f` with the rectangles of the part of a selection in paragraph `i`. Lines
    /// from which the selection continues are filled up to `width`.
    pub fn selection_rects(
        &mut self,
        sys: &mut TextSystem,
        i: usize,
        sel: &Range<usize>,
        width: f32,
        mut f: impl FnMut(Rect),
    ) {
        let own = self.para_range(i);
        let last = own.end - (self.is_piece(i) as usize);
        if sel.is_empty() || sel.start > last || sel.end < own.start {
            return;
        }
        let l = self.layout(sys, i);
        let y = self.paras[i].y;
        // Right-to-left lines can stick out by a fraction of a pixel.
        let limit = if self.look.single_line && !self.look.verbatim { f32::INFINITY } else { width };
        let part = sel.start.max(own.start)..sel.end.min(own.end);
        let part = self.to_layout(i, part.start)..self.to_layout(i, part.end);
        range_rects(l.parley(), part, sel.end > own.end, (width, limit), |r| f(r.translate(pt(0.0, y))));
    }
    /// Calls `f` with the rectangles of the part of a match in paragraph `i`.
    pub fn match_rects(&mut self, sys: &mut TextSystem, i: usize, part: &Range<usize>, mut f: impl FnMut(Rect)) {
        let own = self.para_range(i);
        let l = self.layout(sys, i);
        let y = self.paras[i].y;
        let part = part.start.max(own.start)..part.end.min(own.end);
        let part = self.to_layout(i, part.start)..self.to_layout(i, part.end);
        word_rects(l.parley(), part, |r| f(r.translate(pt(0.0, y))));
    }
    /// The rectangles of the part of the preedit that is being converted.
    pub fn preedit_rects(&mut self, sys: &mut TextSystem, mut f: impl FnMut(Rect)) {
        let Some(p) = self.preedit.clone().filter(|p| !p.active.is_empty()) else { return };
        let i = self.para_at(p.at);
        let l = self.layout(sys, i);
        let (k, y) = (p.at - self.paras[i].start, self.paras[i].y);
        let at = |n| Cursor::from_byte_index(l.parley(), k + n, Affinity::Downstream);
        Selection::new(at(p.active.start), at(p.active.end)).geometry_with(l.parley(), |b, _| {
            f(rect(b.x0 as f32, y + b.y0 as f32, (b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32));
        });
    }

    /// Where the part that is being converted begins, which is where input methods list the
    /// alternatives.
    pub fn active_rect(&mut self, sys: &mut TextSystem) -> Option<Rect> {
        let mut first = None;
        self.preedit_rects(sys, |r| first = first.or(Some(r)));
        first
    }

    // ---- movement ------------------------------------------------------------

    /// One character to the left or right on screen, whatever the writing direction.
    pub fn step(&mut self, sys: &mut TextSystem, c: Caret, right: bool) -> Caret {
        let i = self.para_of(c);
        let l = self.layout(sys, i);
        let p = l.parley();
        let from = self.cursor(i, p, c);
        let go = |c: Cursor| if right { c.next_visual(p) } else { c.previous_visual(p) };
        let mut to = go(from);
        if to.index() == from.index() {
            // Only switched sides of a line wrap, which should not take a key press.
            to = go(to);
        }
        if to.index() != from.index() {
            // Crossing a line wrap to the right continues on the next line.
            let below = Cursor::from_byte_index(p, to.index(), Affinity::Downstream);
            let wraps = below.geometry(p, 0.0).y0 > to.geometry(p, 0.0).y0;
            let to = self.caret(i, if right && !p.is_rtl() && wraps { below } else { to });
            let ends = right && !p.is_rtl() && self.is_piece(i) && to.at == self.paras[i].end();
            return if ends { Caret::new(to.at) } else { to };
        }
        if right != p.is_rtl() {
            let to = Caret::new(self.paras.get(i + 1).map_or(c.at, |p| p.start));
            if self.is_piece(i) { self.step(sys, to, right) } else { to }
        } else if self.goes_on(i, self.paras[i].start) {
            self.step(sys, Caret { at: self.paras[i].start, upstream: true }, right)
        } else {
            Caret::new(i.checked_sub(1).map_or(c.at, |i| self.paras[i].end()))
        }
    }

    /// The end of the word after `at`, or on Windows the start of the next word.
    pub fn next_word(&mut self, sys: &mut TextSystem, at: usize) -> usize {
        let to_start = cfg!(windows);
        let mut i = self.para_at(at);
        let mut at = at;
        if at == self.paras[i].end() && i + 1 < self.paras.len() {
            i += 1;
            at = self.paras[i].start;
            if to_start {
                return at;
            }
        }
        if self.look.masked {
            return self.end();
        }
        let l = self.layout(sys, i);
        let mut c = Cluster::from_byte_index(l.parley(), self.to_layout(i, at));
        let skip_word = |c: &mut Option<Cluster<_>>| {
            *c = c.and_then(|c| c.next_logical());
            while c.is_some_and(|c| !c.is_word_boundary()) {
                *c = c.and_then(|c| c.next_logical());
            }
        };
        let skip_space = |c: &mut Option<Cluster<_>>| {
            while c.is_some_and(|c| c.is_space_or_nbsp()) {
                *c = c.and_then(|c| c.next_logical());
            }
        };
        if to_start && c.is_some_and(|c| !c.is_space_or_nbsp()) {
            skip_word(&mut c);
        }
        skip_space(&mut c);
        if c.is_none() && self.is_piece(i) {
            let next = self.paras[i + 1].start;
            return if to_start { next } else { self.next_word(sys, next) };
        }
        if !to_start {
            skip_word(&mut c);
        }
        c.map_or(self.paras[i].end(), |c| self.position_in_text(i, c.text_range().start))
    }
    /// The start of the word before `at`.
    pub fn previous_word(&mut self, sys: &mut TextSystem, at: usize) -> usize {
        let mut i = self.para_at(at);
        let mut at = at;
        if at == self.paras[i].start && i > 0 {
            i -= 1;
            at = self.paras[i].end();
            if cfg!(windows) && !self.is_piece(i) {
                return at;
            }
        }
        if self.look.masked {
            return 0;
        }
        let l = self.layout(sys, i);
        let before = self.to_layout(i, at).checked_sub(1);
        let mut c = before.and_then(|k| Cluster::from_byte_index(l.parley(), k));
        while c.is_some_and(|c| c.is_space_or_nbsp()) {
            c = c.and_then(|c| c.previous_logical());
        }
        while c.is_some_and(|c| !c.is_word_boundary()) {
            c = c.and_then(|c| c.previous_logical());
        }
        c.map_or(self.paras[i].start, |c| self.position_in_text(i, c.text_range().start))
    }

    /// The start or end of the line on screen.
    pub fn line_edge(&mut self, sys: &mut TextSystem, c: Caret, end: bool) -> Caret {
        let i = self.para_of(c);
        let l = self.layout(sys, i);
        let s = Selection::from(self.cursor(i, l.parley(), c));
        let s = if end { s.line_end(l.parley(), false) } else { s.line_start(l.parley(), false) };
        self.caret(i, s.focus())
    }

    /// One line up or down at the horizontal position `x`, if there is such a line.
    pub fn next_line(&mut self, sys: &mut TextSystem, c: Caret, down: bool, x: f32) -> Option<Caret> {
        let r = self.caret_rect(sys, c);
        let i = self.para_of(c);
        let top = self.paras[i].y;
        let mid = r.center().y - top;
        let l = self.layout(sys, i);
        let line = l.parley().lines().position(|l| mid < l.metrics().block_max_coord).unwrap_or(0);
        let mid_of = |l: &TextLayout, n: usize| {
            l.parley().get(n).map(|l| (l.metrics().block_min_coord + l.metrics().block_max_coord) / 2.0)
        };
        let (i, y) = if down {
            match mid_of(&l, line + 1) {
                Some(y) => (i, y),
                None if i + 1 < self.paras.len() => (i + 1, mid_of(&self.layout(sys, i + 1), 0)?),
                None => return None,
            }
        } else if line > 0 {
            (i, mid_of(&l, line - 1)?)
        } else {
            let i = i.checked_sub(1)?;
            let l = self.layout(sys, i);
            (i, mid_of(&l, l.line_count().saturating_sub(1))?)
        };
        let y = self.paras[i].y + y;
        Some(self.hit(sys, pt(x, y)))
    }

    /// The whole character before `at`, which must not be the start of a paragraph.
    pub fn character_before(&mut self, sys: &mut TextSystem, at: usize) -> Range<usize> {
        let i = self.para_of(Caret { at, upstream: true });
        let l = self.layout(sys, i);
        let c = Cluster::from_byte_index(l.parley(), self.to_layout(i, at).saturating_sub(1));
        c.map_or(at, |c| self.position_in_text(i, c.text_range().start))..at
    }
    /// What the backspace key deletes at `at`.
    pub fn before(&mut self, sys: &mut TextSystem, at: usize) -> Range<usize> {
        let i = self.para_of(Caret { at, upstream: true });
        if at == self.paras[i].start {
            return i.checked_sub(1).map_or(at..at, |i| self.paras[i].end()..at);
        }
        let l = self.layout(sys, i);
        let Some(c) = Cluster::from_byte_index(l.parley(), self.to_layout(i, at) - 1) else { return at..at };
        let start = self.position_in_text(i, c.text_range().start);
        let flag_or_key = |c| matches!(c, '\u{1f1e6}'..='\u{1f1ff}' | '\u{20e3}');
        if c.is_emoji() || self.look.masked || self.text[start..at].contains(flag_or_key) {
            return start..at;
        }
        // Accents and vowel signs typed separately are also deleted separately.
        let last = self.text[start..at].char_indices().next_back().map_or(0, |(n, _)| n);
        start + last..at
    }
    /// What the delete key deletes at `at`.
    pub fn after(&mut self, sys: &mut TextSystem, at: usize) -> Range<usize> {
        let i = self.para_at(at);
        if at == self.paras[i].end() {
            return at..at + self.paras[i].brk;
        }
        let l = self.layout(sys, i);
        let c = Cluster::from_byte_index(l.parley(), self.to_layout(i, at));
        at..c.map_or(at, |c| self.position_in_text(i, c.text_range().end))
    }
}

/// The lines from the one with the byte `at` on, or only the last one. There can be thousands,
/// and as many links or matches in them.
fn lines_from(p: &Parley, at: usize) -> impl Iterator<Item = (usize, crate::parley::layout::Line<'_, TextBrush>)> {
    let (mut first, mut end) = (0, p.len().saturating_sub(1));
    while first < end {
        let middle = (first + end) / 2;
        if p.get(middle).is_some_and(|l| l.text_range().end <= at) { first = middle + 1 } else { end = middle }
    }
    (first..p.len()).filter_map(|n| Some((n, p.get(n)?)))
}

/// Calls `f` with the rectangles of a range of a layout. Lines from which it continues are
/// filled up to the width, also the last one if it goes `on` in what follows. Nothing
/// reaches beyond the limit.
pub(crate) fn range_rects(
    p: &Parley,
    range: Range<usize>,
    on: bool,
    (width, limit): (f32, f32),
    mut f: impl FnMut(Rect),
) {
    let (a, b) = (range.start, range.end);
    let at = |k| Cursor::from_byte_index(p, k, Affinity::Downstream);
    let mut found = Vec::new();
    Selection::new(at(a), at(b)).geometry_with(p, |b, line| {
        let (x0, x1) = (b.x0 as f32, (b.x1 as f32).min(limit));
        found.push((rect(x0, b.y0 as f32, (x1 - x0).max(0.0), (b.y1 - b.y0) as f32), line));
    });
    let mut found = found.into_iter().peekable();
    let last = p.len().saturating_sub(1);
    for (n, line) in lines_from(p, a) {
        let text = line.text_range();
        if text.start > b {
            break;
        }
        // What starts with a line has nothing to fill on the one before.
        let continues = if n == last { on } else { a < text.end && b > text.end };
        let mut mine: Vec<Rect> = std::iter::from_fn(|| found.next_if(|f| f.1 <= n)).map(|(r, _)| r).collect();
        if continues && a <= text.end && b >= text.start {
            let m = line.metrics();
            let (x0, x1) = if p.is_rtl() { (0.0, m.offset) } else { (m.offset + m.advance, width) };
            mine.push(rect(x0, m.block_min_coord, (x1 - x0).max(0.0), m.block_max_coord - m.block_min_coord));
        }
        // Text in both directions can be selected in several places on a line.
        mine.sort_by(|a, b| a.x.total_cmp(&b.x));
        mine.dedup_by(|next, r| {
            let touch = next.x <= r.right() + 0.5;
            if touch {
                r.w = next.right().max(r.right()) - r.x;
            }
            touch
        });
        mine.into_iter().for_each(&mut f);
    }
}

/// Calls `f` with the rectangles of a link or a match in a layout. Unlike in a selection, the
/// space where a line wraps does not belong to it.
pub(crate) fn word_rects(p: &Parley, range: Range<usize>, mut f: impl FnMut(Rect)) {
    for (n, line) in lines_from(p, range.start).map(|(n, l)| (n, l.text_range())) {
        if line.start >= range.end {
            break;
        }
        let (start, mut end) = (range.start.max(line.start), range.end.min(line.end));
        let wraps = end == line.end && n + 1 < p.len();
        while wraps
            && start < end
            && let Some(c) = Cluster::from_byte_index(p, end - 1)
            && (c.is_space_or_nbsp() || c.is_hard_line_break())
        {
            end = c.text_range().start;
        }
        if start < end {
            range_rects(p, start..end, false, (0.0, f32::INFINITY), &mut f);
        }
    }
}

/// Splits into paragraphs. There is always one after a final line break.
fn split(text: &str, base: usize, single: bool, out: &mut Vec<Para>) {
    let mut push = |mut start: usize, mut len: usize, brk| {
        while !single && len > PIECE + SHORT {
            let n = piece(&text[start..]);
            out.push(Para::new(base + start, n, 0));
            (start, len) = (start + n, len - n);
        }
        out.push(Para::new(base + start, len, brk));
    };
    let mut start = 0;
    if !single {
        for (at, _) in text.match_indices('\n') {
            let brk = 1 + text[start..at].ends_with('\r') as usize;
            push(start, at + 1 - brk - start, brk);
            start = at + 1;
        }
    }
    push(start, text.len() - start, 0);
}

/// How much of a very long paragraph to lay out in one piece: up to the last space, or else
/// up to a place where nothing belongs together.
fn piece(text: &str) -> usize {
    let text = &text[..text.floor_char_boundary(PIECE)];
    if let Some((at, c)) = text.char_indices().rfind(|(_, c)| c.is_whitespace())
        && at > PIECE / 2
    {
        return at + c.len_utf8();
    }
    // Latin letters and ideographs, unlike letters that join, marks and parts of emoji.
    let apart = |c: char| matches!(c, ' '..='\u{2ff}' | '\u{3041}'..='\u{3096}' | '\u{3400}'..='\u{9fff}');
    let mut next = false;
    for (at, c) in text.char_indices().rev().take(PIECE / 8) {
        if next && apart(c) {
            return at + c.len_utf8();
        }
        next = apart(c);
    }
    text.len()
}

fn number(paras: &mut [Para], next: &mut u64) {
    for p in paras {
        p.serial = *next;
        *next += 1;
    }
}

fn is_break_or_control(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}
/// Replaces what would break the line or show as a box by a space of the same length
/// in bytes, which keeps offsets valid.
fn visible(c: char) -> char {
    match (is_break_or_control(c), c.len_utf8()) {
        (false, _) => c,
        (_, 1) => ' ',
        (_, 2) => '\u{A0}',
        _ => '\u{2003}',
    }
}

/// Offsets between user-perceived characters, including both ends. The text is not
/// cached, because it may be a secret.
pub(crate) fn characters(sys: &mut TextSystem, text: &str) -> Vec<usize> {
    if text.is_ascii() {
        return (0..=text.len()).collect();
    }
    sys.shaped += 1;
    let mut l: Parley = sys.layouts.ranged_builder(&mut sys.fonts, text, 1.0, false).build(text);
    l.break_all_lines(None);
    let ends = l.lines().flat_map(|l| l.runs()).flat_map(|r| r.clusters().map(|c| c.text_range().end));
    let mut v: Vec<_> = std::iter::once(0).chain(ends).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The smallest replacement that turns `old` into `new`: a range of `old` and the text
/// to put there.
pub(crate) fn diff<'a>(old: &str, new: &'a str) -> (Range<usize>, &'a str) {
    let same = |a: &mut dyn Iterator<Item = (u8, u8)>| a.take_while(|(x, y)| x == y).count();
    let mut a = same(&mut old.bytes().zip(new.bytes()));
    while !old.is_char_boundary(a) || !new.is_char_boundary(a) {
        a -= 1;
    }
    let (o, n) = (&old[a..], &new[a..]);
    let mut b = same(&mut o.bytes().rev().zip(n.bytes().rev()));
    while !o.is_char_boundary(o.len() - b) || !n.is_char_boundary(n.len() - b) {
        b -= 1;
    }
    (a..old.len() - b, &n[..n.len() - b])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str, wrap: Option<f32>) -> (Document, TextSystem) {
        let mut d = Document::default();
        d.set_look(Look { style: TextStyle::new(14.0, 400.0).line_height(20.0 / 14.0), wrap, ..Default::default() });
        d.replace(0..0, text);
        (d, TextSystem::new())
    }
    /// The paragraphs must always be what splitting the whole text would give.
    fn check(d: &Document) {
        let mut want = Vec::new();
        split(&d.text, 0, d.look.single_line, &mut want);
        let key = |p: &Para| (p.start, p.len, p.brk);
        assert_eq!(d.paras.iter().map(key).collect::<Vec<_>>(), want.iter().map(key).collect::<Vec<_>>());
        for w in d.paras.windows(2) {
            assert!((w[0].y + w[0].h - w[1].y).abs() < 0.01);
        }
    }

    #[test]
    fn edits_keep_the_paragraphs_in_step() {
        let (mut d, _) = doc("one\ntwo\r\nthree\n", None);
        check(&d);
        assert_eq!(d.para_count(), 4);
        for (r, s) in [(3..3, "\n"), (0..5, ""), (2..2, "a\nb\nc"), (4..9, "x"), (0..0, "\n\n"), (1..2, "")] {
            d.replace(r, s);
            check(&d);
        }
        // Splitting and joining a two-byte line break.
        let (mut d, _) = doc("a\r\nb", None);
        d.replace(2..2, "x");
        check(&d);
        d.replace(2..3, "");
        check(&d);
        let n = d.end();
        d.replace(0..n, "");
        check(&d);
        assert_eq!(d.para_count(), 1);
    }

    #[test]
    fn only_what_is_selected_is_marked_in_mixed_directions() {
        let (mut d, mut sys) = doc("abc שלום def\nnext", Some(300.0));
        // From within the Hebrew word, whose first half is on the right, to the next line.
        let half = "abc של".len();
        let mut marked = Vec::new();
        d.selection_rects(&mut sys, 0, &(half..d.end()), 300.0, |r| marked.push(r));
        let [a, b] = marked[..] else { panic!("{marked:?}") };
        let word =
            [Caret::new(half), Caret { at: "abc שלום".len(), upstream: true }].map(|c| d.caret_rect(&mut sys, c).x);
        assert!((a.right() - word[0]).abs() < 1.5 && (a.x - word[1]).abs() < 1.5, "{a:?} {word:?}");
        assert!(b.x > a.right() + 5.0 && b.right() == 300.0, "{b:?}");
    }

    #[test]
    fn a_match_ends_with_its_words_where_a_line_wraps() {
        for text in ["of all the words", "שלום לכם ילדים טובים"] {
            let (mut d, mut sys) = doc(text, Some(70.0));
            let (mut all, mut words) = (Vec::new(), 0.0);
            d.match_rects(&mut sys, 0, &(0..text.len()), |r| all.push(r));
            for (at, w) in text.split(' ').map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, w)) {
                d.match_rects(&mut sys, 0, &(at..at + w.len()), |r| words += r.w);
            }
            // One box a line, which has the spaces between its words and none at its end.
            assert!(all.len() > 1 && all.windows(2).all(|r| r[1].y > r[0].y), "{all:?}");
            let space = sys.layout(" . .", &TextStyle::default(), TextOptions::default()).size().w
                - sys.layout(" ..", &TextStyle::default(), TextOptions::default()).size().w;
            let between = text.split(' ').count() - all.len();
            let want = words + between as f32 * space;
            let sum: f32 = all.iter().map(|r| r.w).sum();
            assert!((sum - want).abs() < 1.5, "{sum} {want} {all:?}");
            // What begins with a line leaves no trace on the one before, selected or not.
            let second = d.hit(&mut sys, all[1].center()).at;
            let start = text[..second].rfind(' ').map_or(0, |i| i + 1);
            let mut first = Vec::new();
            d.selection_rects(&mut sys, 0, &(start..text.len()), 70.0, |r| first.push(r.y));
            assert!(first.iter().all(|y| *y >= all[1].y), "{first:?} {all:?}");
        }
    }

    #[test]
    fn very_long_paragraphs_are_laid_out_in_pieces() {
        for (text, word) in [("lorem ipsum ".repeat(5_000), 6), ("漢字かな".repeat(5_000), 3), ("ab".repeat(30_000), 1)]
        {
            let (mut d, mut sys) = doc(&text, Some(200.0));
            let n = d.para_count();
            assert!(n > 5 && d.paras.iter().all(|p| p.len <= PIECE + SHORT && p.len % word == 0));
            assert_eq!(d.whole_para(25_000), 0..text.len());
            assert_eq!(d.paragraph_at(&mut sys, Point::ZERO), 0..text.len());
            // From one piece to the next and back takes one key press per character.
            let edge = d.paras[1].start;
            let one = text.chars().next().unwrap().len_utf8();
            let mut c = Caret::new(edge - one);
            for want in [edge, edge + one] {
                c = d.step(&mut sys, c, true);
                assert_eq!(c.at, want);
            }
            for want in [edge, edge - one] {
                c = d.step(&mut sys, c, false);
                assert_eq!(c.at, want);
            }
            assert_eq!(d.before(&mut sys, edge).end, edge);
            assert!(!d.before(&mut sys, edge).is_empty() && !d.after(&mut sys, edge).is_empty());
            // Both sides of the seam are places for the caret, on lines of their own.
            let end = d.caret_rect(&mut sys, Caret { at: edge, upstream: true });
            let start = d.caret_rect(&mut sys, Caret::new(edge));
            assert!(end.x > 0.0 && start.x == 0.0 && start.y > end.y);
            assert_eq!(d.line_edge(&mut sys, Caret::new(edge - one), true).at, edge);
            assert_eq!(d.next_line(&mut sys, Caret::new(edge), false, 0.0).map(|c| c.at < edge), Some(true));
            let mut marked = 0;
            d.selection_rects(&mut sys, 0, &(edge..edge + 1), 200.0, |_| marked += 1);
            assert_eq!(marked, 0);
            // Pieces do not grow without end or become tiny.
            for _ in 0..30 {
                d.replace(edge..edge, &"x".repeat(500));
            }
            d.replace(edge + 1..edge + 36_000, "");
            d.replace(99..201, "\n");
            assert!(d.paras.iter().all(|p| p.len <= PIECE + 2 * SHORT));
            let covered: usize = d.paras.iter().map(|p| p.len + p.brk).sum();
            assert_eq!(covered, d.end());
            assert_eq!(d.whole_para(50), 0..99);
            assert_eq!(d.whole_para(100), 100..d.end());
            let all = d.end();
            d.replace(0..all, "");
            assert_eq!(d.para_count(), 1);
        }
        // Whatever is deleted, no empty line stays behind.
        let (mut d, _) = doc(&"a ".repeat(6_000), Some(200.0));
        let edge = d.paras[1].start;
        d.replace(edge..d.end(), "");
        assert_eq!(d.para_count(), 1);
    }

    #[test]
    fn differences_are_minimal_and_respect_characters() {
        assert_eq!(diff("hello", "heLlo"), (2..3, "L"));
        assert_eq!(diff("aaa", "aa"), (2..3, ""));
        assert_eq!(diff("", "x"), (0..0, "x"));
        // Both letters start with the same byte.
        assert_eq!(diff("aéb", "aèb"), (1..3, "è"));
        assert_eq!(diff("same", "same"), (4..4, ""));
    }

    #[test]
    fn steps_over_whole_characters() {
        let text = "e\u{301}👩\u{200d}👩\u{200d}👧🇩🇪x\ny";
        let (mut d, mut sys) = doc(text, None);
        let mut c = Caret::default();
        let mut stops = vec![];
        for _ in 0..7 {
            c = d.step(&mut sys, c, true);
            stops.push(c.at);
        }
        assert_eq!(stops, [3, 21, 29, 30, 31, 32, 32]);
        for want in [31, 30, 29, 21, 3, 0, 0] {
            c = d.step(&mut sys, c, false);
            assert_eq!(c.at, want);
        }
    }

    #[test]
    fn deleting_takes_what_was_typed_as_one() {
        // Emoji go as a whole, letters lose one mark after the other.
        for (text, starts) in [
            ("a🇩🇪", vec![1, 0]),
            ("1\u{fe0f}\u{20e3}", vec![0]),
            ("👍🏽👨\u{200d}👩\u{200d}👧", vec![8, 0]),
            ("🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}", vec![0]),
            ("❤\u{fe0f}", vec![0]),
            ("e\u{301}\u{323}", vec![3, 1, 0]),
            ("ที่", vec![6, 3, 0]),
            ("한", vec![0]),
            ("a\r\nb", vec![3, 1, 0]),
        ] {
            let (mut d, mut sys) = doc(text, None);
            for start in starts {
                let r = d.before(&mut sys, d.end());
                assert_eq!(r, start..d.end(), "{text:?}");
                d.replace(r, "");
            }
        }
    }

    #[test]
    fn right_to_left_text_moves_the_way_it_looks() {
        let (mut d, mut sys) = doc("שלום\nab", None);
        // The paragraph starts at its right edge, so left goes forward.
        let c = d.step(&mut sys, Caret::default(), false);
        assert_eq!(c.at, 2);
        assert_eq!(d.step(&mut sys, c, true).at, 0);
        let end = Caret { at: 8, upstream: true };
        assert_eq!(d.step(&mut sys, end, false).at, 9);
        assert_eq!(d.step(&mut sys, Caret::new(9), false).at, 8);
    }

    #[test]
    fn walking_across_a_wrap_takes_one_step_per_character() {
        let (mut d, mut sys) = doc("wrap this text", Some(60.0));
        let l = d.layout(&mut sys, 0);
        assert!(l.line_count() > 1);
        let mut c = Caret::default();
        for n in 1..=14 {
            c = d.step(&mut sys, c, true);
            assert_eq!(c.at, n);
        }
        for n in (0..14).rev() {
            c = d.step(&mut sys, c, false);
            assert_eq!(c.at, n);
        }
    }

    #[test]
    fn words_stop_at_punctuation_and_lines() {
        let (mut d, mut sys) = doc("foo  bar.baz\nqux", None);
        let mut at = d.end();
        let mut stops = vec![];
        while at > 0 {
            at = d.previous_word(&mut sys, at);
            stops.push(at);
        }
        if cfg!(windows) {
            assert_eq!(stops, [13, 12, 5, 0]);
        } else {
            assert_eq!(stops, [13, 5, 0]);
        }
        assert_eq!(d.next_word(&mut sys, 0), if cfg!(windows) { 5 } else { 3 });
        assert_eq!(d.next_word(&mut sys, 13), 16);
        // At the very end of a word that is one letter long.
        let (mut d, mut sys) = doc("hello w", None);
        assert_eq!(d.previous_word(&mut sys, 7), 6);
    }

    #[test]
    fn masks_hide_everything_but_the_length() {
        let (mut d, mut sys) = doc("a b\u{301}👩\u{200d}👧 c", None);
        d.set_look(Look { masked: true, single_line: true, ..d.look.clone() });
        assert_eq!(d.layout(&mut sys, 0).parley().text_len(), 6 * BULLET.len_utf8());
        assert_eq!(d.next_word(&mut sys, 0), d.end());
        assert_eq!(d.step(&mut sys, Caret::new(2), true).at, 5);
        assert_eq!(d.before(&mut sys, 5), 2..5);
        assert_eq!(d.word_at(&mut sys, Point::ZERO), 0..d.end());
    }

    #[test]
    fn estimates_become_exact_without_losing_their_place() {
        let long = "many words that will certainly wrap several times at this width ".repeat(3);
        let text = [long.as_str(); 1000].join("\n");
        let (mut d, mut sys) = doc(&text, Some(200.0));
        d.measure_to(&mut sys, f32::INFINITY);
        check(&d);
        assert!(d.live <= KEEP + 1);
        let h = d.height();
        let line = d.layout(&mut sys, 0).size().h;
        assert!((h - line * 1000.0).abs() < 1.0);
    }
}
