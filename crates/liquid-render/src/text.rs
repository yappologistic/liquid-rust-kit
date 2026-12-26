//! Text layout on top of `parley`, with a cache so widgets can ask for the same
//! layout every frame at no cost.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontFamilyName, FontStyle, FontWeight, GenericFamily, Layout,
    LayoutContext, LineHeight, OverflowWrap, StyleProperty,
};

use crate::{Color, LayoutDirection, Size, size};

/// The bundled variable font used when the platform has no suitable system font.
pub const INTER: &[u8] = include_bytes!("../assets/InterVariable.ttf");

/// Which typeface to use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontFace {
    /// The system interface font on macOS and the bundled Inter elsewhere.
    #[default]
    System,
    /// Inter on every platform, for pixel-identical output.
    Inter,
    Mono,
    Serif,
    Named(Arc<str>),
}

/// Character style. Sizes are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub face: FontFace,
    pub size: f32,
    /// 100 to 900, any value in between works with variable fonts.
    pub weight: f32,
    pub italic: bool,
    /// Multiple of the font size.
    pub line_height: f32,
    /// Extra space between letters in logical pixels.
    pub tracking: f32,
    pub underline: bool,
    pub strikethrough: bool,
    /// Gives all digits the same width, for values that change in place.
    pub tabular: bool,
}
impl Default for TextStyle {
    fn default() -> Self {
        TextStyle::new(14.0, 400.0)
    }
}
impl TextStyle {
    pub const fn new(size: f32, weight: f32) -> Self {
        TextStyle {
            face: FontFace::System,
            size,
            weight,
            italic: false,
            line_height: 1.3,
            tracking: 0.0,
            underline: false,
            strikethrough: false,
            tabular: false,
        }
    }
    pub fn size(mut self, v: f32) -> Self {
        self.size = v;
        self
    }
    pub fn weight(mut self, v: f32) -> Self {
        self.weight = v;
        self
    }
    pub fn line_height(mut self, v: f32) -> Self {
        self.line_height = v;
        self
    }
    pub fn tracking(mut self, v: f32) -> Self {
        self.tracking = v;
        self
    }
    pub fn face(mut self, v: FontFace) -> Self {
        self.face = v;
        self
    }
    pub fn mono(self) -> Self {
        self.face(FontFace::Mono)
    }
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    pub fn tabular(mut self) -> Self {
        self.tabular = true;
        self
    }
    fn hash_into(&self, h: &mut impl Hasher) {
        self.face.hash(h);
        for v in [self.size, self.weight, self.line_height, self.tracking] {
            v.to_bits().hash(h);
        }
        (self.italic, self.underline, self.strikethrough, self.tabular).hash(h);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// Left, or right in a right-to-left interface.
    #[default]
    Start,
    Center,
    /// Right, or left in a right-to-left interface.
    End,
    Justify,
}

/// Paragraph options.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextOptions {
    /// Wraps at this width.
    pub max_width: Option<f32>,
    pub align: TextAlign,
    /// Cuts the text with an ellipsis after this many lines.
    pub max_lines: Option<usize>,
    /// Where `Start` is. The `text` method of the contexts passed to widgets fills this in
    /// from the surroundings. Letters always run the way their script does.
    pub direction: Option<LayoutDirection>,
    /// For text that can be edited in a right-to-left interface: it occupies the whole of
    /// `max_width`, and starts where its own language does. `direction` only counts for
    /// text without letters.
    pub natural: bool,
}
impl TextOptions {
    pub fn width(w: f32) -> Self {
        TextOptions { max_width: Some(w), ..Default::default() }
    }
    /// One line, shortened with an ellipsis to fit `w`.
    pub fn single_line(w: f32) -> Self {
        TextOptions { max_width: Some(w), max_lines: Some(1), ..Default::default() }
    }
}

/// A span's own colour, or `None` to use the colour given when drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextBrush(pub Option<Color>);

/// Overrides for part of a text.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpan {
    /// Byte range within the text.
    pub range: Range<usize>,
    pub style: TextStyle,
    pub color: Option<Color>,
}

/// Shaped and wrapped text.
pub struct TextLayout {
    pub(crate) layout: Layout<TextBrush>,
    size: Size,
    truncated: bool,
}
impl TextLayout {
    /// Wraps a layout made with `parley` directly, such as one from a text editor.
    pub fn from_parley(layout: Layout<TextBrush>) -> Self {
        let size = size(layout.width(), layout.height());
        TextLayout { layout, size, truncated: false }
    }
    pub fn parley(&self) -> &Layout<TextBrush> {
        &self.layout
    }
    pub fn size(&self) -> Size {
        self.size
    }
    pub fn line_count(&self) -> usize {
        self.layout.len()
    }
    /// Distance from the top to the first baseline.
    pub fn baseline(&self) -> f32 {
        self.layout.first_baseline().unwrap_or(0.0)
    }
    /// Whether text was cut off by [`TextOptions::max_lines`].
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }
}
impl std::fmt::Debug for TextLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextLayout").field("size", &self.size).finish_non_exhaustive()
    }
}

/// Fonts, shaping scratch space and the layout cache.
pub struct TextSystem {
    pub fonts: FontContext,
    pub layouts: LayoutContext<TextBrush>,
    cache: HashMap<u64, (Arc<TextLayout>, u64)>,
    generation: u64,
}
impl Default for TextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl TextSystem {
    pub fn new() -> Self {
        let mut fonts = FontContext::new();
        fonts.collection.register_fonts(parley::fontique::Blob::new(Arc::new(INTER)), None);
        TextSystem { fonts, layouts: LayoutContext::new(), cache: HashMap::new(), generation: 0 }
    }
    /// Makes a font file available by family name. Returns the names it contains.
    pub fn register_font(&mut self, data: Vec<u8>) -> Vec<String> {
        let ids = self.fonts.collection.register_fonts(parley::fontique::Blob::new(Arc::new(data)), None);
        self.cache.clear();
        ids.iter().filter_map(|(id, _)| self.fonts.collection.family_name(*id).map(str::to_owned)).collect()
    }
    /// Forgets layouts that were not requested since the last few calls. Call once per frame.
    pub fn end_frame(&mut self) {
        self.generation += 1;
        if self.generation.is_multiple_of(64) {
            let g = self.generation;
            self.cache.retain(|_, (_, used)| g - *used < 128);
        }
    }
    /// The font stack for a face.
    pub fn family(face: &FontFace) -> FontFamily<'static> {
        use FontFamilyName as N;
        let emoji = N::Generic(GenericFamily::Emoji);
        let inter = N::named("Inter");
        let list = match face {
            FontFace::System if cfg!(target_os = "macos") => {
                vec![N::Generic(GenericFamily::SystemUi), inter, emoji]
            }
            FontFace::System | FontFace::Inter => vec![inter, emoji, N::Generic(GenericFamily::SystemUi)],
            FontFace::Mono => vec![
                N::Generic(GenericFamily::UiMonospace),
                N::named("Cascadia Mono"),
                N::named("Menlo"),
                N::Generic(GenericFamily::Monospace),
                inter,
                emoji,
            ],
            FontFace::Serif => vec![N::Generic(GenericFamily::UiSerif), N::Generic(GenericFamily::Serif), inter, emoji],
            FontFace::Named(n) => vec![N::Named(n.to_string().into()), inter, emoji],
        };
        FontFamily::List(list.into())
    }
    /// The `parley` properties for a style, for use with builders and editors.
    pub fn properties(s: &TextStyle) -> Vec<StyleProperty<'static, TextBrush>> {
        let mut v = vec![
            StyleProperty::FontFamily(Self::family(&s.face)),
            StyleProperty::FontSize(s.size),
            StyleProperty::FontWeight(FontWeight::new(s.weight)),
            StyleProperty::FontStyle(if s.italic { FontStyle::Italic } else { FontStyle::Normal }),
            StyleProperty::LineHeight(LineHeight::FontSizeRelative(s.line_height)),
            StyleProperty::LetterSpacing(s.tracking),
            StyleProperty::Underline(s.underline),
            StyleProperty::Strikethrough(s.strikethrough),
            StyleProperty::OverflowWrap(OverflowWrap::Anywhere),
        ];
        // Parsing CSS strings keeps this independent of the setting types.
        v.push(StyleProperty::FontVariations(parley::FontVariations::Source(format!("\"opsz\" {}", s.size).into())));
        let features = if s.tabular { "\"tnum\" 1" } else { "" };
        v.push(StyleProperty::FontFeatures(parley::FontFeatures::Source(features.into())));
        v
    }

    pub fn layout(&mut self, text: &str, style: &TextStyle, opts: TextOptions) -> Arc<TextLayout> {
        self.layout_rich(text, style, &[], opts)
    }

    /// Lays out text in which `spans` override the base style.
    pub fn layout_rich(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[TextSpan],
        opts: TextOptions,
    ) -> Arc<TextLayout> {
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        style.hash_into(&mut h);
        for s in spans {
            s.range.hash(&mut h);
            s.style.hash_into(&mut h);
            s.color.map(|c| c.to_array().map(f32::to_bits)).hash(&mut h);
        }
        (opts.max_width.map(f32::to_bits), opts.align, opts.max_lines, opts.direction, opts.natural).hash(&mut h);
        let key = h.finish();
        if let Some((l, used)) = self.cache.get_mut(&key) {
            *used = self.generation;
            return l.clone();
        }
        let l = Arc::new(self.build(text, style, spans, opts));
        self.cache.insert(key, (l.clone(), self.generation));
        l
    }

    fn shape(&mut self, text: &str, style: &TextStyle, spans: &[TextSpan], opts: TextOptions) -> Layout<TextBrush> {
        let mut b = self.layouts.ranged_builder(&mut self.fonts, text, 1.0, false);
        for p in Self::properties(style) {
            b.push_default(p);
        }
        for s in spans {
            let (a, e) = (s.range.start.min(text.len()), s.range.end.min(text.len()));
            if a >= e || !text.is_char_boundary(a) || !text.is_char_boundary(e) {
                continue;
            }
            for p in Self::properties(&s.style) {
                b.push(p, a..e);
            }
            b.push(StyleProperty::Brush(TextBrush(s.color)), a..e);
        }
        let mut l = b.build(text);
        // Half a pixel of slack stops text from wrapping at its own measured width.
        l.break_all_lines(opts.max_width.map(|w| w.max(0.0) + 0.5));
        l
    }

    fn build(&mut self, text: &str, style: &TextStyle, spans: &[TextSpan], opts: TextOptions) -> TextLayout {
        let mut l = self.shape(text, style, spans, opts);
        let mut truncated = false;
        if let Some(max) = opts.max_lines.map(|m| m.max(1)).filter(|m| l.len() > *m) {
            truncated = true;
            // Start from where the last allowed line ends and shorten until the
            // ellipsis fits too.
            let mut end = l.get(max - 1).map_or(0, |line| line.text_range().end).min(text.len());
            loop {
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                let cut = format!("{}…", text[..end].trim_end());
                l = self.shape(&cut, style, spans, opts);
                if l.len() <= max || end == 0 {
                    break;
                }
                end -= 1;
            }
        }
        if opts.direction.is_some_and(LayoutDirection::is_rtl) {
            return Self::align_from_right(l, truncated, text, opts);
        }
        let align = match opts.align {
            TextAlign::Start => Alignment::Start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => Alignment::End,
            TextAlign::Justify => Alignment::Justify,
        };
        l.set_alignment(align, AlignmentOptions::default());
        // Aligned text occupies the whole width it was aligned in.
        let w = match (opts.align, opts.max_width) {
            (TextAlign::Start, _) | (_, None) => l.width(),
            (_, Some(w)) => w,
        };
        let size = size(w, l.height());
        TextLayout { layout: l, size, truncated }
    }

    fn align_from_right(mut l: Layout<TextBrush>, truncated: bool, text: &str, opts: TextOptions) -> TextLayout {
        let left = opts.natural && !l.is_rtl() && text.contains(char::is_alphabetic);
        let (start, end) = if left { (Alignment::Left, Alignment::Right) } else { (Alignment::Right, Alignment::Left) };
        let align = match opts.align {
            TextAlign::Start => start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => end,
            TextAlign::Justify => Alignment::Justify,
        };
        // Text that merely starts at the right is as wide as its longest line, and lines up
        // at that line's edge. Everything else occupies the whole width.
        let w = match opts.max_width {
            Some(w) if opts.natural || opts.align != TextAlign::Start => w,
            _ => l.width(),
        };
        let last = (opts.align == TextAlign::Justify).then_some(start);
        l.set_alignment(align, AlignmentOptions { last_line_alignment: last, ..Default::default() });
        // Alignment takes effect when lines are broken. The width leaves them as they are.
        let lines = l.len();
        l.break_all_lines(Some(w + 0.01));
        if l.len() != lines {
            l.break_all_lines(opts.max_width.map(|w| w.max(0.0) + 0.5));
        }
        let size = size(w, l.height());
        TextLayout { layout: l, size, truncated }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_truncates_and_caches() {
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        let text = "The quick brown fox jumps over the lazy dog";
        let one = t.layout(text, &s, TextOptions::default());
        assert_eq!(one.line_count(), 1);
        // A layout must fit in the width it reports.
        assert_eq!(t.layout(text, &s, TextOptions::width(one.size().w)).line_count(), 1);
        assert!(t.layout(text, &s, TextOptions::width(100.0)).line_count() > 2);
        let cut = t.layout(text, &s, TextOptions::single_line(100.0));
        assert!(cut.is_truncated() && cut.line_count() == 1 && cut.size().w <= 101.0);
        assert!(Arc::ptr_eq(&one, &t.layout(text, &s, TextOptions::default())));
    }

    #[test]
    fn right_to_left_text_starts_at_the_right() {
        use LayoutDirection::*;
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        // Where the lines of a text begin and end.
        let lines = |l: &TextLayout| -> Vec<(f32, f32)> {
            // Spaces at the end of a line stick out.
            let (a, b) = if l.parley().is_rtl() { (1.0, 0.0) } else { (0.0, 1.0) };
            let edges = |m: &parley::LineMetrics| {
                (m.offset + a * m.hanging_advance, m.offset + m.advance - b * m.hanging_advance)
            };
            l.parley().lines().map(|l| edges(l.metrics())).collect()
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;
        for text in ["The quick brown fox jumps over the lazy dog", "שלום עולם, זה טקסט ארוך יותר משורה אחת"]
        {
            let opts = TextOptions { direction: Some(RightToLeft), ..TextOptions::width(120.0) };
            let l = t.layout(text, &s, opts);
            assert!(l.line_count() > 1 && l.size().w <= 120.5);
            for (_, end) in lines(&l) {
                assert!(near(end, l.size().w), "{text}: {end} {:?}", l.size());
            }
            let ends = lines(&t.layout(text, &s, TextOptions { align: TextAlign::End, ..opts }));
            assert!(ends.iter().all(|(start, _)| near(*start, 0.0)), "{ends:?}");
            // With more room than it needs.
            let l = t.layout("שלום", &s, TextOptions { max_width: Some(300.0), ..opts });
            let (start, end) = lines(&l)[0];
            assert!(near(start, 0.0) && near(end, l.size().w) && l.size().w < 100.0);
        }
        // What is being edited follows its own language, if it has one.
        let mut start = |text: &str| {
            let opts = TextOptions { direction: Some(RightToLeft), natural: true, ..TextOptions::width(300.0) };
            lines(&t.layout(text, &s, opts))[0].0
        };
        assert!(start("abc") < 1.0 && start("שלום") > 200.0);
        assert!(start("12") > 200.0 && start("") > 299.0);
    }

    #[test]
    fn truncation_handles_multibyte_text() {
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        for w in [0.0, 10.0, 40.0] {
            t.layout("héllo wörld 👩‍👩‍👧 日本語テキスト", &s, TextOptions::single_line(w));
        }
    }

    #[test]
    fn weight_changes_the_bundled_font() {
        let mut t = TextSystem::new();
        let w = |t: &mut TextSystem, w| {
            t.layout("Hamburg", &TextStyle::new(30.0, w).face(FontFace::Inter), TextOptions::default()).size().w
        };
        assert!(w(&mut t, 700.0) > w(&mut t, 400.0));
    }
}
