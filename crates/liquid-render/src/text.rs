//! Text layout on top of `parley`, with a cache so widgets can ask for the same
//! layout every frame at no cost.

use std::hash::{BuildHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use foldhash::HashMap;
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
    /// Letters of equal width, as for code: the usual one of the system.
    Mono,
    /// Letters with serifs, as in books: the usual one of the system.
    Serif,
    /// A font that is installed or was added by the app, by the name of its family.
    Named(Arc<str>),
}

/// Character style. Sizes are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// The typeface.
    pub face: FontFace,
    /// Height of the letters in logical pixels.
    pub size: f32,
    /// 100 to 900, any value in between works with variable fonts.
    pub weight: f32,
    /// Slanted letters.
    pub italic: bool,
    /// Multiple of the font size.
    pub line_height: f32,
    /// Extra space between letters in logical pixels.
    pub tracking: f32,
    /// A line below the text.
    pub underline: bool,
    /// A line through the text.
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
    /// A style with this size and weight. 400 is regular and 700 is bold.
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
    /// The same style in another size.
    pub fn size(mut self, v: f32) -> Self {
        self.size = v;
        self
    }
    /// The same style in another weight, from 100 to 900.
    pub fn weight(mut self, v: f32) -> Self {
        self.weight = v;
        self
    }
    /// The same style with other distances between lines, as a multiple of the size.
    pub fn line_height(mut self, v: f32) -> Self {
        self.line_height = v;
        self
    }
    /// The same style with more space between letters, or less if negative.
    pub fn tracking(mut self, v: f32) -> Self {
        self.tracking = v;
        self
    }
    /// The same style in another typeface.
    pub fn face(mut self, v: FontFace) -> Self {
        self.face = v;
        self
    }
    /// The same style in letters of equal width, as for code.
    pub fn mono(self) -> Self {
        self.face(FontFace::Mono)
    }
    /// The same style with slanted letters.
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    /// The same style with digits of equal width.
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

/// Where lines go when there is space left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// Left, or right in a right-to-left interface.
    #[default]
    Start,
    /// In the middle.
    Center,
    /// Right, or left in a right-to-left interface.
    End,
    /// Lines reach both sides, except for the last one.
    Justify,
}

/// Paragraph options.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextOptions {
    /// Wraps at this width.
    pub max_width: Option<f32>,
    /// Where lines go when there is space left.
    pub align: TextAlign,
    /// Cuts the text with an ellipsis after this many lines.
    pub max_lines: Option<usize>,
    /// Whether the ellipsis goes in the middle, for names whose end matters as much as their
    /// beginning, such as those of files.
    pub cut_middle: bool,
    /// Makes the lines of a short text about equally long, instead of filling each up and
    /// leaving a single word for the last one.
    pub balance: bool,
    /// Where `Start` is, whatever the language of the text: left if this is `None`. The
    /// `text` method of the contexts passed to widgets fills this in from the surroundings.
    /// Letters always run the way their script does.
    pub direction: Option<LayoutDirection>,
    /// For text that can be edited: it occupies the whole of `max_width`, and starts where
    /// its own language does. `direction` only counts for text without letters.
    pub natural: bool,
}
impl TextOptions {
    /// Text that wraps at this width.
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
    /// The style of this part, in place of that of the text.
    pub style: TextStyle,
    /// The colour of this part, or `None` for that of the text.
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
    /// What `parley` made of the text, with every line and letter.
    pub fn parley(&self) -> &Layout<TextBrush> {
        &self.layout
    }
    /// How much space the text takes.
    pub fn size(&self) -> Size {
        self.size
    }
    /// How many lines there are after wrapping.
    pub fn line_count(&self) -> usize {
        self.layout.len()
    }
    /// Distance from the top to the first baseline.
    pub fn baseline(&self) -> f32 {
        self.layout.first_baseline().unwrap_or(0.0)
    }
    /// Whether it has the same letters in the same places.
    pub(crate) fn looks_like(&self, other: &TextLayout) -> bool {
        fn glyphs(l: &TextLayout) -> impl Iterator<Item = (u32, f32, f32)> + '_ {
            l.layout
                .lines()
                .flat_map(|l| l.items())
                .filter_map(|i| match i {
                    parley::PositionedLayoutItem::GlyphRun(r) => Some(r),
                    _ => None,
                })
                .flat_map(|r| r.positioned_glyphs().map(|g| (g.id, g.x, g.y)).collect::<Vec<_>>())
        }
        std::ptr::eq(self, other) || self.size == other.size && glyphs(self).eq(glyphs(other))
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
    /// The fonts that `parley` knows.
    pub fonts: FontContext,
    /// What `parley` keeps from one text to the next.
    pub layouts: LayoutContext<TextBrush>,
    /// How often glyphs had to be found for a text so far, which is what takes long.
    pub shaped: usize,
    language: Option<parley::Language>,
    /// The fonts for Chinese characters in all other languages.
    usual_chinese: Option<Vec<parley::fontique::FamilyId>>,
    #[cfg(not(any(windows, target_os = "macos")))]
    emoji: Option<Option<parley::fontique::FamilyId>>,
    /// Different each time an app runs, so that nobody can write a text that is taken for
    /// another one.
    hasher: foldhash::quality::RandomState,
    cache: HashMap<u64, (Arc<TextLayout>, u64)>,
    /// The last layout in the cache for each text, whatever its options were.
    latest: HashMap<u64, u64>,
    /// How many layouts there were after old ones had been forgotten.
    kept: usize,
    generation: u64,
}
impl Default for TextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl TextSystem {
    /// Finds the fonts of the system and adds the bundled ones.
    pub fn new() -> Self {
        let mut fonts = FontContext::new();
        fonts.collection.register_fonts(parley::fontique::Blob::new(Arc::new(INTER)), None);
        TextSystem::with(fonts)
    }
    fn with(fonts: FontContext) -> Self {
        TextSystem {
            fonts,
            layouts: LayoutContext::new(),
            language: None,
            usual_chinese: None,
            #[cfg(not(any(windows, target_os = "macos")))]
            emoji: None,
            hasher: Default::default(),
            cache: HashMap::default(),
            latest: HashMap::default(),
            kept: 0,
            generation: 0,
            shaped: 0,
        }
    }
    /// The language of the texts to come, such as `ja`. It decides between fonts for characters
    /// that several languages share, such as those of Chinese and Japanese.
    pub fn set_language(&mut self, tag: &str) {
        let language = parley::Language::parse(tag).ok();
        if self.language != language {
            self.language = language;
            self.prefer_fonts_of(language);
        }
    }
    /// Puts a font for `language` before all others that have Chinese characters. Telling the
    /// language of each text instead would be slow: what is found for most pairs of a script and
    /// a language is not kept, so the system would be asked again for every new text.
    fn prefer_fonts_of(&mut self, language: Option<parley::Language>) {
        use parley::fontique::{FallbackKey, Script};
        let all = &mut self.fonts.collection;
        let chinese = |l: Option<&parley::Language>| FallbackKey::new(Script::from_bytes(*b"Hani"), l);
        let usual = self.usual_chinese.get_or_insert_with(|| all.fallback_families(chinese(None)).collect());
        let own = language.filter(|l| matches!(l.language(), "zh" | "ja" | "ko")).map(|l| {
            // The simplified characters of China go by the same key as the usual fonts.
            let same = chinese(Some(&l)).is_default();
            if same { parley::Language::parse("zh-SG").unwrap_or(l) } else { l }
        });
        let own: Vec<_> =
            own.iter().flat_map(|l| all.fallback_families(chinese(Some(l))).collect::<Vec<_>>()).collect();
        let first = if own.is_empty() { &*usual } else { &own };
        all.set_fallbacks(chinese(None), first.iter().copied());
        // On Linux, the one name for emoji stands for a long list of all other fonts as well, in
        // no good order. The fonts for interfaces come first now.
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let emoji = *self.emoji.get_or_insert_with(|| all.generic_families(GenericFamily::Emoji).next());
            let mut fonts: Vec<_> = emoji.into_iter().chain(own).collect();
            fonts.extend(all.generic_families(GenericFamily::SystemUi));
            all.set_generic_families(GenericFamily::Emoji, fonts.into_iter());
        }
    }
    /// The language set last, or `None` if there is none.
    pub fn language(&self) -> Option<parley::Language> {
        self.language
    }
    /// Makes a font file available by family name. Returns the names it contains.
    pub fn register_font(&mut self, data: Vec<u8>) -> Vec<String> {
        let ids = self.fonts.collection.register_fonts(parley::fontique::Blob::new(Arc::new(data)), None);
        self.cache.clear();
        self.latest.clear();
        ids.iter().filter_map(|(id, _)| self.fonts.collection.family_name(*id).map(str::to_owned)).collect()
    }
    /// Finds the fonts for code, emoji and other scripts, on another thread. The first text that
    /// needs one of them would otherwise wait for the system to look through all of its fonts.
    pub fn look_ahead(&self) {
        let mut text = TextSystem::with(self.fonts.clone());
        let find = move || {
            for (face, sample) in [(FontFace::Mono, "a"), (FontFace::System, "\u{1F600}字"), (FontFace::Serif, "a")] {
                text.layout(sample, &TextStyle::new(14.0, 400.0).face(face), TextOptions::default());
            }
        };
        if let Err(e) = std::thread::Builder::new().name("fonts".into()).spawn(find) {
            log::warn!("no thread for finding fonts: {e}");
        }
    }
    /// Forgets layouts that nobody holds and that were not requested since the last few calls.
    /// Call once per frame.
    pub fn end_frame(&mut self) {
        self.generation += 1;
        // While a window is resized, every frame may bring as many new ones as there are texts.
        let many = self.cache.len() > 2 * self.kept + 1000;
        if many || self.generation.is_multiple_of(64) {
            let (g, frames) = (self.generation, if many { 3 } else { 128 });
            self.cache.retain(|_, (l, used)| g - *used < frames || Arc::strong_count(l) > 1);
            self.latest.retain(|_, key| self.cache.contains_key(key));
            self.kept = self.cache.len();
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

    /// Lays out a text in one style. The same text with the same options comes from the cache.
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
        let mut h = self.hasher.build_hasher();
        text.hash(&mut h);
        self.language.hash(&mut h);
        style.hash_into(&mut h);
        for s in spans {
            s.range.hash(&mut h);
            s.style.hash_into(&mut h);
            s.color.map(|c| c.to_array().map(f32::to_bits)).hash(&mut h);
        }
        let content = h.finish();
        (opts.max_width.map(f32::to_bits), opts.align, opts.max_lines, opts.direction, opts.natural).hash(&mut h);
        (opts.cut_middle, opts.balance).hash(&mut h);
        let key = h.finish();
        if let Some((l, used)) = self.cache.get_mut(&key) {
            *used = self.generation;
            return l.clone();
        }
        // Only the lines break elsewhere if the text was there with another width.
        let known = self.latest.get(&content).and_then(|key| self.cache.get(key));
        let whole = known.map(|(l, _)| l.layout.clone());
        let l = Arc::new(self.build(text, style, spans, opts, whole));
        if !l.truncated {
            self.latest.insert(content, key);
        }
        self.cache.insert(key, (l.clone(), self.generation));
        l
    }

    fn shape(&mut self, text: &str, style: &TextStyle, spans: &[TextSpan]) -> Layout<TextBrush> {
        self.shaped += 1;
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
        b.build(text)
    }

    /// `whole` is the text without anything cut off, however it was wrapped.
    fn build(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[TextSpan],
        opts: TextOptions,
        whole: Option<Layout<TextBrush>>,
    ) -> TextLayout {
        let rtl = opts.direction.is_some_and(LayoutDirection::is_rtl);
        // Text that is being edited starts where its own language does, if it has one.
        let (start, end) = match opts.natural && (!rtl || text.contains(char::is_alphabetic)) {
            true => (Alignment::Start, Alignment::End),
            false if rtl => (Alignment::Right, Alignment::Left),
            false => (Alignment::Left, Alignment::Right),
        };
        let align = match opts.align {
            TextAlign::Start => start,
            TextAlign::Center => Alignment::Center,
            TextAlign::End => end,
            TextAlign::Justify => Alignment::Justify,
        };
        let last = if opts.align == TextAlign::Justify { start } else { align };
        // Text that merely starts at one side is as wide as its longest line. All other text
        // occupies the whole width.
        let full = opts.max_width.map(|w| w.max(0.0)).filter(|_| opts.natural || opts.align != TextAlign::Start);
        // How wide the longest line is turns out too late to put lines at the right of it.
        // A single line is there already.
        let again = full.is_none() && opts.max_width.is_some() && align == Alignment::Right;
        let place = if again { (Alignment::Left, Alignment::Left) } else { (align, last) };

        let mut l = whole.unwrap_or_else(|| self.shape(text, style, spans));
        break_lines(&mut l, opts.max_width, place, full);
        let mut wrap = opts.max_width;
        if let Some(w) = opts.max_width.filter(|_| opts.balance && !text.contains('\n')) {
            wrap = Some(balanced(&mut l, w));
            break_lines(&mut l, wrap, place, full);
        }
        let mut truncated = false;
        if let Some(max) = opts.max_lines.map(|m| m.max(1)).filter(|m| l.len() > *m) {
            truncated = true;
            wrap = opts.max_width;
            if opts.cut_middle && spans.is_empty() {
                l = self.cut_middle(text, style, |l| {
                    break_lines(l, wrap, place, full);
                    l.len() <= max
                });
                let size = size(full.unwrap_or(l.width()), l.height());
                return TextLayout { layout: l, size, truncated };
            }
            // Shorten what would fill the last allowed line until the ellipsis fits too.
            let room = opts.max_width.map_or(f32::MAX, |w| w.max(0.0) + 0.5);
            // Neither balanced lines nor justified ones, whose spaces are stretched, tell what fits.
            break_lines(&mut l, opts.max_width, (Alignment::Left, Alignment::Left), None);
            let mut ends = ends_within(&l, text, max - 1, room);
            loop {
                let end = ends.pop().unwrap_or(0);
                l = self.shape(&format!("{}…", text[..end].trim_end()), style, spans);
                break_lines_until(&mut l, opts.max_width, place, full, max - 1);
                let fits = l.get(max - 1).is_none_or(|line| line_width(&line) <= room);
                if fits || end == 0 {
                    break;
                }
            }
        }
        if again && l.len() > 1 {
            let w = l.width();
            break_lines(&mut l, wrap, (align, last), Some(w));
        }
        let size = size(full.unwrap_or(l.width()), l.height());
        TextLayout { layout: l, size, truncated }
    }

    /// Leaves out as little as possible in the middle of a text until it fits.
    fn cut_middle(
        &mut self,
        text: &str,
        style: &TextStyle,
        mut fits: impl FnMut(&mut Layout<TextBrush>) -> bool,
    ) -> Layout<TextBrush> {
        let chars: Vec<char> = text.chars().collect();
        let mut try_with = |keep: usize| {
            let (head, tail) = (keep.div_ceil(2), keep / 2);
            let head: String = chars[..head].iter().collect();
            let tail: String = chars[chars.len() - tail..].iter().collect();
            let mut l = self.shape(&format!("{}…{}", head.trim_end(), tail.trim_start()), style, &[]);
            let fits = fits(&mut l);
            (l, fits)
        };
        let (mut lo, mut hi) = (0, chars.len());
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if try_with(mid).1 { lo = mid } else { hi = mid }
        }
        try_with(lo).0
    }
}

/// The smallest width at which text takes no more lines than at `max`. Long text stays as it
/// is: nobody notices how it ends, and it would only get narrower.
fn balanced(l: &mut Layout<TextBrush>, max: f32) -> f32 {
    let n = l.len();
    if !(2..=5).contains(&n) {
        return max;
    }
    let (mut lo, mut hi) = (max * 0.4, max);
    while hi - lo > 1.0 {
        let mid = (lo + hi) / 2.0;
        l.break_all_lines(Some(mid));
        let whole = l.lines().all(|l| l.break_reason() != parley::layout::BreakReason::Emergency);
        if l.len() <= n && whole { hi = mid } else { lo = mid }
    }
    hi
}

/// Where a text could end in line `n`, were that line not broken between words but filled to
/// the last letter. The last place is the furthest.
fn ends_within(l: &Layout<TextBrush>, text: &str, n: usize, room: f32) -> Vec<usize> {
    let start = l.get(n).map_or(0, |line| line.text_range().start);
    let mut letters: Vec<_> = l
        .lines()
        .skip(n)
        .flat_map(|line| {
            line.runs().flat_map(|run| run.clusters().map(|c| (c.text_range().end, c.advance())).collect::<Vec<_>>())
        })
        .collect();
    letters.sort_unstable_by_key(|(end, _)| *end);
    let stop = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let mut x = 0.0;
    let fitting = letters.into_iter().take_while(|(end, w)| {
        x += w;
        *end <= stop && x <= room
    });
    std::iter::once(start).chain(fitting.map(|(end, _)| end)).collect()
}

/// The width of a line without the space it ends with.
fn line_width(line: &parley::Line<TextBrush>) -> f32 {
    let m = line.metrics();
    m.advance - m.hanging_advance
}

/// Breaks text that is wrapped at `max` into lines, and aligns them within a width, or
/// within the longest line if there is none. `place` is the alignment, and that of the last
/// line of each paragraph.
fn break_lines(l: &mut Layout<TextBrush>, max: Option<f32>, place: (Alignment, Alignment), within: Option<f32>) {
    break_lines_until(l, max, place, within, usize::MAX);
}

/// Like [`break_lines`], but line `last` takes all that is left.
fn break_lines_until(
    l: &mut Layout<TextBrush>,
    max: Option<f32>,
    place: (Alignment, Alignment),
    within: Option<f32>,
    last: usize,
) {
    // Alignment takes effect when lines are broken.
    l.set_alignment(place.0, AlignmentOptions { last_line_alignment: Some(place.1), ..Default::default() });
    // Half a pixel of slack stops text from wrapping at its own measured width.
    let max = max.map(|w| w.max(0.0) + 0.5);
    let max = max.unwrap_or(f32::MAX);
    let mut lines = l.break_lines();
    lines.state_mut().set_layout_max_advance(if last == usize::MAX { max } else { f32::INFINITY });
    for n in 0.. {
        lines.state_mut().set_line_max_advance(if n == last { f32::MAX } else { max });
        if lines.break_next().is_none() {
            break;
        }
        if let Some(w) = within {
            // Without the slack.
            lines.set_prior_line_width(w);
        }
    }
    lines.finish();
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

    /// Desktops with fonts for only one of the languages have nothing to choose from.
    #[test]
    #[cfg(not(any(windows, target_os = "macos")))]
    fn chinese_characters_are_drawn_by_a_font_for_the_language() {
        use parley::fontique::Script;
        let mut t = TextSystem::new();
        // Some font, as if it were made for Japanese.
        let Some(some) = t.fonts.collection.generic_families(GenericFamily::SystemUi).last() else { return };
        let japanese = (Script::from_bytes(*b"Hani"), "ja");
        t.fonts.collection.set_fallbacks(japanese, [some].into_iter());
        let mut second = |tag: &str| {
            t.set_language(tag);
            t.fonts.collection.generic_families(GenericFamily::Emoji).nth(1)
        };
        let usual = second("en");
        assert_eq!([second("ja"), second("de"), second("ja-JP")], [Some(some), usual, Some(some)]);
        let mut fallback = |tag: &str| {
            t.set_language(tag);
            t.fonts.collection.fallback_families(Script::from_bytes(*b"Hani")).next()
        };
        let usual = fallback("en");
        assert_eq!([fallback("ja"), fallback("de")], [Some(some), usual]);
    }

    /// Asking the system for fonts takes longer than anything else. The answer is only kept for
    /// some pairs of a script and a language, and is asked for again in each new text with any
    /// other pair.
    #[test]
    fn no_text_asks_for_fonts_again_in_any_language() {
        use parley::fontique::{FallbackKey, Script};
        let mut t = TextSystem::new();
        let scripts = [*b"Latn", *b"Hani", *b"Hira", *b"Arab", *b"Cyrl"].map(Script::from_bytes);
        for tag in ["en", "de-CH", "ja", "zh-Hans", "ko", "ar", "fa-IR", "ru"] {
            t.set_language(tag);
            let l = t.layout("Row 漢字 かな صف Ряд", &TextStyle::new(14.0, 400.0), TextOptions::default());
            let pairs =
                l.parley().styles().iter().flat_map(|s| scripts.map(|c| FallbackKey::new(c, s.locale.as_ref())));
            assert_eq!(pairs.filter(|p| !p.is_tracked()).count(), 0, "{tag}");
        }
    }

    #[test]
    fn another_width_only_breaks_lines_elsewhere() {
        let lines = |l: &TextLayout| -> Vec<_> {
            let line = |l: parley::Line<TextBrush>| {
                let runs = l.items().filter_map(|i| match i {
                    parley::PositionedLayoutItem::GlyphRun(r) => {
                        let glyphs = r.positioned_glyphs().map(|g| (g.id, g.x.to_bits(), g.y.to_bits()));
                        Some(glyphs.collect::<Vec<_>>())
                    }
                    _ => None,
                });
                (l.text_range(), runs.collect::<Vec<_>>())
            };
            l.parley().lines().map(line).collect()
        };
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        for (text, align, direction) in [LATIN, HEBREW, "one\ntwo words\n\nthree"].iter().flat_map(|t| {
            let aligns = [TextAlign::Start, TextAlign::Center, TextAlign::End, TextAlign::Justify];
            let directions = [None, Some(LayoutDirection::RightToLeft)];
            aligns.into_iter().flat_map(move |a| directions.map(|d| (*t, a, d)))
        }) {
            let opts = TextOptions { align, direction, ..Default::default() };
            t.layout(text, &s, opts);
            for max_width in [Some(90.0), Some(300.0), Some(40.0), None, Some(1000.0), Some(91.0)] {
                let opts = TextOptions { max_width, ..opts };
                let before = t.shaped;
                let l = t.layout(text, &s, opts);
                assert_eq!(t.shaped, before);
                let fresh = t.build(text, &s, &[], opts, None);
                assert_eq!(l.size(), fresh.size(), "{text} {opts:?}");
                assert_eq!(lines(&l), lines(&fresh), "{text} {opts:?}");
            }
        }
    }

    #[test]
    fn layouts_that_nobody_needs_do_not_pile_up() {
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        let held = t.layout("held", &s, TextOptions::default());
        // A window with many texts is resized for a while.
        for w in 0..60 {
            for i in 0..100 {
                t.layout(&format!("text {i}"), &s, TextOptions::width(100.0 + w as f32));
            }
            t.end_frame();
        }
        assert!(t.cache.len() < 1500, "{}", t.cache.len());
        for _ in 0..200 {
            t.end_frame();
        }
        assert_eq!(t.cache.len(), 1);
        // What is still shown somewhere has not to be found again.
        assert!(Arc::ptr_eq(&held, &t.layout("held", &s, TextOptions::default())));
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

    const LATIN: &str = "The quick brown fox jumps over the lazy dog and runs away";
    const HEBREW: &str = "שלום עולם, זה טקסט ארוך יותר משורה אחת ועוד קצת";

    /// Where the glyphs of each line begin and end when they are drawn, without the space
    /// at the end of the line.
    fn ink(l: &TextLayout) -> Vec<(f32, f32)> {
        let line = |line: parley::Line<TextBrush>| {
            let (mut from, mut to) = (f32::MAX, f32::MIN);
            for item in line.items() {
                let parley::PositionedLayoutItem::GlyphRun(r) = item else { continue };
                (from, to) = (from.min(r.offset()), to.max(r.offset() + r.advance()));
            }
            if from > to {
                (from, to) = (line.metrics().offset, line.metrics().offset);
            }
            let space = line.metrics().hanging_advance;
            if l.parley().is_rtl() { (from + space, to) } else { (from, to - space) }
        };
        l.parley().lines().map(line).collect()
    }
    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.05
    }

    /// Wrapped, on one line, with line breaks, cut off, and with spans.
    fn layouts(t: &mut TextSystem, text: &str, opts: TextOptions) -> Vec<Arc<TextLayout>> {
        let s = TextStyle::new(14.0, 400.0);
        let end = text.char_indices().nth(20).unwrap().0;
        let span = TextSpan { range: 4..end, style: TextStyle::new(19.0, 700.0), color: None };
        // As wide as a line can be before it wraps.
        let tight = t.layout(text, &s, TextOptions::default()).size().w;
        let all = vec![
            t.layout(text, &s, opts),
            t.layout(&text[..end], &s, TextOptions { max_width: Some(400.0), ..opts }),
            t.layout(text, &s, TextOptions { max_width: Some(tight), ..opts }),
            t.layout(&format!("{}\n\n{text}", &text[..end]), &s, opts),
            t.layout(text, &s, TextOptions { max_lines: Some(1), ..opts }),
            t.layout(text, &s, TextOptions { max_lines: Some(2), ..opts }),
            t.layout_rich(text, &s, std::slice::from_ref(&span), opts),
            t.layout_rich(text, &s, &[span], TextOptions { max_lines: Some(2), ..opts }),
        ];
        assert!(all[0].line_count() > 2 && all[1].line_count() == 1 && all[2].line_count() == 1);
        assert!(all[4].is_truncated() && all[5].is_truncated() && all[7].is_truncated());
        all
    }

    #[test]
    fn lines_are_where_their_alignment_says_and_inside_the_text() {
        use LayoutDirection::*;
        let mut t = TextSystem::new();
        for (text, direction) in
            [LATIN, HEBREW].iter().flat_map(|t| [None, Some(LeftToRight), Some(RightToLeft)].map(|d| (*t, d)))
        {
            let opts = TextOptions { direction, ..TextOptions::width(150.0) };
            let rtl = direction == Some(RightToLeft);
            let mut all = |align| layouts(&mut t, text, TextOptions { align, ..opts });
            let start = all(TextAlign::Start);
            for align in [TextAlign::Start, TextAlign::Center, TextAlign::End, TextAlign::Justify] {
                for (i, (l, start)) in all(align).iter().zip(&start).enumerate() {
                    let name = format!("{align:?} {direction:?} {i} {text}");
                    let (lines, w) = (ink(l), l.size().w);
                    let breaks = |l: &TextLayout| l.parley().lines().map(|l| l.text_range()).collect::<Vec<_>>();
                    assert_eq!(breaks(l), breaks(start), "{name}: alignment must not change where lines break");
                    let last = |n: usize| {
                        let next = l.parley().get(n + 1);
                        next.is_none_or(|next| {
                            next.text_range().start > 0
                                && l.parley().get(n).unwrap().break_reason() == parley::layout::BreakReason::Explicit
                        })
                    };
                    for (n, (a, b)) in lines.iter().enumerate() {
                        assert!(*a > -0.05 && *b < w + 0.05, "{name}: {a} to {b} is not inside of {w}");
                        let fits = match align {
                            TextAlign::Center => near(*a, w - b),
                            TextAlign::Justify if !last(n) => near(*a, 0.0) && near(*b, w),
                            TextAlign::End => near(if rtl { *a } else { w - b }, 0.0),
                            _ => near(if rtl { w - b } else { *a }, 0.0),
                        };
                        assert!(fits, "{name}: line {n} goes from {a} to {b} of {w}");
                    }
                    if align == TextAlign::Start {
                        let widest = lines.iter().map(|(a, b)| b - a).fold(0.0, f32::max);
                        assert!(near(w, widest), "{name}: {w} is not {widest}");
                    }
                }
            }
        }
    }

    #[test]
    fn text_without_a_width_is_aligned_within_its_longest_line() {
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        for text in ["ab\nabcdef", "שלו\nשלום עולם"] {
            for (align, left, right) in [
                (TextAlign::Start, 0.0, 1.0),
                (TextAlign::Center, 0.5, 0.5),
                (TextAlign::End, 1.0, 0.0),
                (TextAlign::Justify, 0.0, 1.0),
            ] {
                for direction in [LayoutDirection::LeftToRight, LayoutDirection::RightToLeft] {
                    let opts = TextOptions { align, direction: Some(direction), ..Default::default() };
                    let l = t.layout(text, &s, opts);
                    let (lines, w) = (ink(&l), l.size().w);
                    let free = w - (lines[0].1 - lines[0].0);
                    let at = if direction.is_rtl() { right } else { left };
                    assert!(free > 10.0 && near(lines[0].0, free * at), "{align:?} {direction:?} {text}: {lines:?}");
                    assert!(near(lines[1].0, 0.0) && near(lines[1].1, w), "{align:?} {direction:?} {text}: {lines:?}");
                }
            }
        }
    }

    #[test]
    fn edited_text_starts_where_its_language_does_in_any_interface() {
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        for direction in [LayoutDirection::LeftToRight, LayoutDirection::RightToLeft] {
            let opts = TextOptions { direction: Some(direction), natural: true, ..TextOptions::width(300.0) };
            for (text, right) in [("abc", false), ("שלום", true), ("12", direction.is_rtl())] {
                let l = t.layout(text, &s, opts);
                let (a, b) = ink(&l)[0];
                assert_eq!(l.size().w, 300.0);
                assert!(near(if right { 300.0 - b } else { a }, 0.0), "{direction:?} {text}: {a} {b}");
                let l = t.layout(text, &s, TextOptions { align: TextAlign::End, ..opts });
                let (a, b) = ink(&l)[0];
                assert!(near(if right { a } else { 300.0 - b }, 0.0), "{direction:?} {text}: {a} {b}");
            }
        }
    }

    #[test]
    fn balanced_lines_are_about_equally_long() {
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        let text = "Do you want to keep the changes you made to this document today";
        let widths = |l: &TextLayout| -> Vec<f32> { ink(l).iter().map(|(a, b)| b - a).collect() };
        // The width at which one word is left over.
        let w = (150..500).map(|w| w as f32).find(|w| {
            let last = widths(&t.layout(text, &s, TextOptions::width(*w)));
            last.len() == 2 && last[1] < 50.0
        });
        let opts = TextOptions::width(w.unwrap());
        for align in [TextAlign::Start, TextAlign::Center, TextAlign::End] {
            let l = t.layout(text, &s, TextOptions { balance: true, align, ..opts });
            let lines = widths(&l);
            assert!(lines.len() == 2 && lines[1] > lines[0] * 0.7, "{lines:?}");
            assert_eq!(l.size().w == opts.max_width.unwrap(), align != TextAlign::Start);
        }
        // A word is not taken apart for it.
        let l = t.layout("A Donaudampfschifffahrtsgesellschaft", &s, TextOptions { balance: true, ..opts });
        assert_eq!(l.line_count(), t.layout("A Donaudampfschifffahrtsgesellschaft", &s, opts).line_count());
    }

    #[test]
    fn a_cut_leaves_out_as_little_as_possible() {
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        let text = "Benachrichtigungen zurücksetzen und mit Voreinstellungen weiterarbeiten";
        let width = |t: &mut TextSystem, text: &str| t.layout(text, &s, TextOptions::default()).size().w;
        // Room for a part of the second word.
        let part = width(&mut t, "Benachrichtigungen zurück…");
        let cut = t.layout(text, &s, TextOptions::single_line(part + 1.0));
        assert!(cut.is_truncated() && cut.line_count() == 1);
        assert!((cut.size().w - part).abs() < 0.5, "{} of {part}", cut.size().w);
        // The last of several lines is filled too, and the ones before it still end with a word.
        let two = TextOptions { max_width: Some(part + 1.0), max_lines: Some(2), ..Default::default() };
        let two = t.layout(text, &s, two);
        assert!(two.is_truncated() && two.line_count() == 2);
        assert_eq!(two.layout.get(0).unwrap().text_range(), 0.."Benachrichtigungen ".len());
        let last = line_width(&two.layout.get(1).unwrap());
        assert!(last > part - 12.0 && last <= part + 1.5, "{last} of {part}");
        // A mark stays with its letter, and the next paragraph on its own line.
        let half = width(&mut t, "Cafe…");
        let cut = t.layout("Cafe\u{301}teria", &s, TextOptions::single_line(half + 1.0));
        assert!((cut.size().w - half).abs() < 0.5);
        let one = t.layout("One\nTwo", &s, TextOptions::single_line(500.0));
        assert!((one.size().w - width(&mut t, "One…")).abs() < 0.5);
    }

    #[test]
    fn names_can_be_cut_in_the_middle() {
        let mut t = TextSystem::new();
        let s = TextStyle::new(14.0, 400.0);
        let name = "Minutes of the general meeting 2026 (final).pdf";
        let opts = TextOptions { cut_middle: true, ..TextOptions::single_line(150.0) };
        let l = t.layout(name, &s, opts);
        assert!(l.is_truncated() && l.line_count() == 1);
        assert!((120.0..=150.5).contains(&l.size().w), "it uses the room: {:?}", l.size());
        // The end is there: its last letters are where they would be alone.
        let end = t.layout("l).pdf", &s, TextOptions::default()).size().w;
        let whole = t.layout("Minutes…l).pdf", &s, TextOptions::default());
        assert!(l.parley().text_len() >= whole.parley().text_len() && l.size().w > end);
        for w in [0.0, 5.0, 30.0] {
            t.layout("👩‍👩‍👧 日本語テキスト.txt", &s, TextOptions { max_width: Some(w), ..opts });
        }
        let room = TextOptions { max_width: Some(900.0), ..opts };
        assert!(!t.layout(name, &s, room).is_truncated());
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
