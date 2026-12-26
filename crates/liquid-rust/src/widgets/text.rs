//! Text and icons.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use super::editing::{EditState, Editable, Look, range_rects, word_rects};
use crate::{
    AccessCx, Action, Binding, BuildCx, Color, Constraints, Cursor, Cx, El, Env, Event, EventCx, Icon, LayoutCx,
    PaintCx, Point, PointerButton, Rect, Size, TextAlign, TextLayout, TextOptions, TextSpan, TextStyle, Theme, View,
    Widget, impl_view, size,
};

/// A step in the type scale.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextRole {
    LargeTitle,
    Title,
    Title2,
    Title3,
    Headline,
    #[default]
    Body,
    Callout,
    Subheadline,
    Footnote,
    Caption,
}
impl TextRole {
    /// The size, weight and line height that belong to it.
    pub fn style(self, t: &Theme) -> &TextStyle {
        let t = &t.typography;
        match self {
            TextRole::LargeTitle => &t.large_title,
            TextRole::Title => &t.title,
            TextRole::Title2 => &t.title2,
            TextRole::Title3 => &t.title3,
            TextRole::Headline => &t.headline,
            TextRole::Body => &t.body,
            TextRole::Callout => &t.callout,
            TextRole::Subheadline => &t.subheadline,
            TextRole::Footnote => &t.footnote,
            TextRole::Caption => &t.caption,
        }
    }
}

/// How prominent text and icons are.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Emphasis {
    #[default]
    Primary,
    Secondary,
    Tertiary,
    Quaternary,
}
impl Emphasis {
    /// The colour that belongs to it, on what is in `env`.
    pub fn color(self, env: &Env) -> Color {
        if let Some(c) = env.foreground {
            // Usually on a colour, where faint text is harder to read than on the background.
            let more = env.theme.increase_contrast;
            return match self {
                Emphasis::Primary => c,
                Emphasis::Secondary => c.fade(if more { 1.0 } else { 0.82 }),
                Emphasis::Tertiary => c.fade(if more { 0.85 } else { 0.55 }),
                Emphasis::Quaternary => c.fade(if more { 0.5 } else { 0.3 }),
            };
        }
        let k = &env.theme.colors;
        match self {
            Emphasis::Primary => k.label,
            Emphasis::Secondary => k.secondary_label,
            Emphasis::Tertiary => k.tertiary_label,
            Emphasis::Quaternary => k.quaternary_label,
        }
    }
}

/// Displays text. Strings can be used as views directly for plain body text.
#[must_use]
pub struct Text {
    text: String,
    role: Option<TextRole>,
    style: Option<TextStyle>,
    weight: Option<f32>,
    italic: bool,
    mono: bool,
    tabular: bool,
    underline: bool,
    strikethrough: bool,
    color: Option<Color>,
    emphasis: Emphasis,
    align: TextAlign,
    max_lines: Option<usize>,
    spans: Vec<TextSpan>,
    highlights: Vec<Range<usize>>,
    balanced: bool,
    cut_middle: bool,
    selectable: bool,
    heading: bool,
}

/// Text that wraps to the width it is offered. Without a role such as
/// [`headline`](Text::headline) it is body text, or in the [`font`](crate::View::font) set
/// around it.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// text("Offline since yesterday").footnote().secondary()
/// # }
/// ```
pub fn text(t: impl Into<String>) -> Text {
    Text {
        text: t.into(),
        role: None,
        style: None,
        weight: None,
        italic: false,
        mono: false,
        tabular: false,
        underline: false,
        strikethrough: false,
        color: None,
        emphasis: Emphasis::Primary,
        align: TextAlign::Start,
        max_lines: None,
        spans: Vec::new(),
        highlights: Vec::new(),
        balanced: false,
        cut_middle: false,
        selectable: false,
        heading: false,
    }
}

macro_rules! roles {
    ($($f:ident $r:ident),+) => {
        $(#[doc = concat!("The size and weight of [`TextRole::", stringify!($r), "`].")]
        pub fn $f(self) -> Self { self.role(TextRole::$r) })+
    };
}
impl Text {
    /// The step in the type scale. The methods below are shorter.
    pub fn role(mut self, r: TextRole) -> Self {
        self.role = Some(r);
        self
    }
    roles!(large_title LargeTitle, title Title, title2 Title2, title3 Title3, headline Headline, body Body,
        callout Callout, subheadline Subheadline, footnote Footnote, caption Caption);
    /// Replaces the whole style.
    pub fn style(mut self, s: TextStyle) -> Self {
        self.style = Some(s);
        self
    }
    /// How thick the letters are, from 100 to 900. Regular is 400.
    pub fn weight(mut self, w: f32) -> Self {
        self.weight = Some(w);
        self
    }
    /// Thick letters, a weight of 700.
    pub fn bold(self) -> Self {
        self.weight(700.0)
    }
    /// Slightly thicker letters than usual, a weight of 500.
    pub fn medium(self) -> Self {
        self.weight(500.0)
    }
    /// A weight of 600, between medium and bold.
    pub fn semibold(self) -> Self {
        self.weight(600.0)
    }
    /// Slanted letters.
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    /// Letters of equal width, as for code.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// Digits of equal width, so that changing numbers do not jitter.
    pub fn tabular(mut self) -> Self {
        self.tabular = true;
        self
    }
    /// Draws a line below the text.
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    /// Draws a line through the text.
    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }
    /// Overrides the colour, which otherwise comes from around the text.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    /// How much the text stands out.
    pub fn emphasis(mut self, e: Emphasis) -> Self {
        self.emphasis = e;
        self
    }
    /// For text that matters less.
    pub fn secondary(self) -> Self {
        self.emphasis(Emphasis::Secondary)
    }
    /// For text that can be missed without harm.
    pub fn tertiary(self) -> Self {
        self.emphasis(Emphasis::Tertiary)
    }
    /// Where lines go when the text has more space than it needs.
    pub fn text_align(mut self, a: TextAlign) -> Self {
        self.align = a;
        self
    }
    /// Cuts the text with an ellipsis after `n` lines.
    pub fn max_lines(mut self, n: usize) -> Self {
        self.max_lines = Some(n);
        self
    }
    /// Cuts the text with an ellipsis instead of wrapping it.
    pub fn single_line(self) -> Self {
        self.max_lines(1)
    }
    /// Puts the ellipsis of a text that is too long in the middle, so that names of files keep
    /// their ending. Use it together with [`single_line`](Text::single_line).
    pub fn truncate_middle(mut self) -> Self {
        self.cut_middle = true;
        self
    }
    /// Makes all lines of a short text about equally long, so that no word is left over for the
    /// last one. For titles and messages of up to five lines; dialogs and empty states do it by
    /// themselves.
    pub fn balanced(mut self) -> Self {
        self.balanced = true;
        self
    }
    /// Marks parts of the text, such as everything that a search has found. Ranges are in bytes.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { query: String }
    /// # fn view(app: &App) -> impl View<App> {
    /// let title = "Notes from the lighthouse";
    /// text(title).highlights(title.match_indices(&app.query).map(|(i, m)| i..i + m.len()))
    /// # }
    /// ```
    pub fn highlights(mut self, ranges: impl IntoIterator<Item = Range<usize>>) -> Self {
        self.highlights = ranges.into_iter().filter(|r| !r.is_empty()).collect();
        self
    }
    /// Makes a link out of a part of the text, given in bytes. It can be clicked, the Tab key
    /// stops at it, and screen readers know what it is. More links can be added to the result.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { page: u32 }
    /// # fn view(app: &App) -> impl View<App> {
    /// text("Read the terms and the privacy notice.")
    ///     .footnote()
    ///     .link(9..14, |app: &mut App, _| app.page = 1)
    ///     .link(23..37, |app, _| app.page = 2)
    /// # }
    /// ```
    pub fn link<S: 'static>(self, range: Range<usize>, f: impl Fn(&mut S, &mut Cx) + 'static) -> LinkedText<S> {
        LinkedText { text: self, links: Vec::new() }.link(range, f)
    }
    /// Overrides style and colour for parts of the text.
    pub fn spans(mut self, spans: impl IntoIterator<Item = TextSpan>) -> Self {
        self.spans = spans.into_iter().collect();
        self
    }
    /// Tells screen readers that a part of the page begins here, which people can jump to. It
    /// looks as before.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App;
    /// # fn view(app: &App) -> impl View<App> {
    /// text("Payment").title3().as_heading()
    /// # }
    /// ```
    pub fn as_heading(mut self) -> Self {
        self.heading = true;
        self
    }
    /// Lets people select the text and copy it. It looks the same, and the Tab key does
    /// not stop at it. Clicks and taps still reach what is around it, such as the row of a
    /// list.
    pub fn selectable(mut self) -> Self {
        self.selectable = true;
        self
    }

    fn resolve(&self, env: &Env) -> TextStyle {
        let mut s = match (&self.style, self.role, &env.font) {
            (Some(s), _, _) => s.clone(),
            (None, Some(r), _) => r.style(&env.theme).clone(),
            (None, None, Some(f)) => f.clone(),
            (None, None, None) => env.theme.typography.body.clone(),
        };
        if let Some(w) = self.weight {
            s.weight = w;
        }
        if self.mono {
            s = s.mono();
        }
        s.italic |= self.italic;
        s.tabular |= self.tabular;
        s.underline |= self.underline;
        s.strikethrough |= self.strikethrough;
        s
    }
    fn options(&self, max_width: Option<f32>, env: &Env) -> TextOptions {
        TextOptions {
            max_width,
            max_lines: self.max_lines,
            direction: Some(env.direction),
            balance: self.balanced,
            cut_middle: self.cut_middle,
            ..Default::default()
        }
    }
    fn ink(&self, env: &Env) -> Color {
        self.color.unwrap_or_else(|| self.emphasis.color(env))
    }
    /// Faded as a whole, along with parts that have a colour of their own.
    fn opacity(env: &Env) -> f32 {
        if env.disabled { 0.45 } else { 1.0 }
    }
}
impl<S: 'static> View<S> for Text {
    fn el(self) -> El<S> {
        if self.selectable { El::new(Selectable::new(self)) } else { El::new(self) }
    }
}

#[doc(hidden)]
#[derive(Default)]
pub struct Wrapped(Option<f32>, Option<Arc<TextLayout>>);
impl<S: 'static> Widget<S> for Text {
    type State = Wrapped;
    fn layout(&mut self, st: &mut Wrapped, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let style = self.resolve(cx.env());
        let max_width = c.max.w.is_finite().then_some(c.max.w);
        let mut opts = self.options(max_width, cx.env());
        // A width that is given does not have to be found out first.
        let given = max_width == Some(c.min.w);
        if given {
            opts.align = self.align;
        }
        let sys = cx.text_system();
        let mut l = sys.borrow_mut().layout_rich(&self.text, &style, &self.spans, opts);
        let mut w = l.size().w.ceil();
        if self.align != TextAlign::Start && !given {
            // Aligned text is wrapped again at its final width, so that short lines
            // move within the space it really occupies.
            w = c.clamp(size(w, 0.0)).w;
            opts = TextOptions { max_width: Some(w), align: self.align, ..opts };
            l = sys.borrow_mut().layout_rich(&self.text, &style, &self.spans, opts);
        }
        if let Some(area) = &cx.env().area {
            let TextOptions { max_width: wrap, align, max_lines, balance, .. } = opts;
            let (spans, direction) = (self.spans.clone(), cx.env().direction);
            let look = Look { style, wrap, align, max_lines, balance, spans, direction, ..Look::verbatim() };
            area.put(cx.id(), &self.text, look);
        }
        st.0 = opts.max_width;
        cx.set_baseline(Some(l.baseline()));
        let h = l.size().h.ceil();
        st.1 = Some(l);
        c.clamp(size(w, h))
    }
    fn paint(&mut self, st: &mut Wrapped, cx: &mut PaintCx<S>) {
        let style = self.resolve(cx.env());
        let opts = TextOptions { align: self.align, ..self.options(st.0, cx.env()) };
        let l = cx.text_system().borrow_mut().layout_rich(&self.text, &style, &self.spans, opts);
        let at = cx.bounds().origin();
        let marked = cx.theme().highlight();
        for r in &self.highlights {
            mark(cx, &l, |f| word_rects(l.parley(), r.clone(), |r| f(r, 3.0, marked)));
        }
        if let Some(r) = cx.env().area.as_ref().and_then(|a| a.selected(cx.id())) {
            let t = cx.theme();
            let selected = cx.env().tint_bar().alpha(if t.is_dark() { 0.42 } else { 0.24 });
            let c = if cx.is_window_active() { selected } else { t.colors.fill };
            let (w, r) = (l.size().w, r.start..r.end.min(l.parley().text_len()));
            mark(cx, &l, |f| range_rects(l.parley(), r, false, (w, w), |r| f(r, 2.0, c)));
        }
        let color = self.ink(cx.env());
        cx.scene.push_opacity(Text::opacity(cx.env()));
        cx.scene.text(&l, at, color);
        cx.scene.pop_opacity();
    }
    fn access(&self, _: &Wrapped, cx: &AccessCx) -> Option<accesskit::Node> {
        if self.text.is_empty() {
            return None;
        }
        if self.heading {
            return Some(cx.node(accesskit::Role::Heading, self.text.clone()));
        }
        let mut n = accesskit::Node::new(accesskit::Role::Label);
        n.set_value(self.text.clone());
        Some(n)
    }
}

/// Fills what is behind a part of a text that is drawn at the place of its element.
fn mark<S: 'static>(cx: &mut PaintCx<S>, l: &TextLayout, rects: impl FnOnce(&mut dyn FnMut(Rect, f32, Color))) {
    let box_ = Rect::from_origin_size(cx.bounds().origin(), l.size());
    // Text runs the way its script does in any interface.
    let (to, mirror) = (cx.node.to_window(box_).origin(), cx.scene.set_mirror(None));
    rects(&mut |r, radius, c| cx.scene.fill(r.translate(to), radius, c));
    cx.scene.set_mirror(mirror);
}

/// Text with links in it. Create one with [`Text::link`].
#[must_use]
pub struct LinkedText<S: 'static> {
    text: Text,
    links: Vec<(Range<usize>, Action<S>)>,
}
impl_view!(LinkedText<S>);
impl<S: 'static> LinkedText<S> {
    /// Adds another link. See [`Text::link`].
    pub fn link(mut self, range: Range<usize>, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        if self.text.text.get(range.clone()).is_some_and(|t| !t.is_empty()) {
            self.links.push((range, Rc::new(f)));
        }
        self
    }
}
#[doc(hidden)]
#[derive(Default)]
pub struct LinkedState {
    wrapped: Wrapped,
    /// Where the lines of each link are, relative to the text.
    places: Vec<Vec<Rect>>,
    hover: Option<usize>,
    pressed: Option<usize>,
}
impl LinkedState {
    fn link_at(&self, p: Point) -> Option<usize> {
        self.places.iter().position(|rects| rects.iter().any(|r| r.contains(p)))
    }
}
impl<S: 'static> Widget<S> for LinkedText<S> {
    type State = LinkedState;
    fn build(&mut self, _: &mut LinkedState, cx: &mut BuildCx<S>) {
        let env = &cx.env().clone();
        // On a colour, only the line tells it apart.
        let color = env.foreground.is_none().then(|| env.theme.text_color(env.tint));
        for (range, action) in &self.links {
            // Bold words stay bold, so every style in it gets a line of its own.
            let inside = |at: &usize| range.start < *at && *at < range.end;
            let mut cuts: Vec<_> =
                self.text.spans.iter().flat_map(|s| [s.range.start, s.range.end]).filter(inside).collect();
            cuts.extend([range.start, range.end]);
            cuts.sort_unstable();
            cuts.dedup();
            for part in cuts.windows(2) {
                let around = self.text.spans.iter().rfind(|s| s.range.contains(&part[0]));
                let mut style = around.map_or_else(|| self.text.resolve(env), |s| s.style.clone());
                style.underline = true;
                self.text.spans.push(TextSpan { range: part[0]..part[1], style, color });
            }
            let label = self.text.text[range.clone()].to_owned();
            cx.children.push(El::new(LinkPart { label, action: action.clone() }));
        }
    }
    fn layout(&mut self, st: &mut LinkedState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let s = Widget::<S>::layout(&mut self.text, &mut st.wrapped, cx, c);
        let Some(l) = st.wrapped.1.clone() else { return s };
        let (w, end, rtl) = (l.size().w, l.parley().text_len(), cx.env().direction.is_rtl());
        st.places.clear();
        for (i, (range, _)) in self.links.iter().enumerate() {
            let mut lines = Vec::new();
            word_rects(l.parley(), range.start..range.end.min(end), |r| {
                lines.push(if rtl { r.mirrored(w) } else { r });
            });
            let all = lines.iter().copied().reduce(|a, b| a.union(&b)).unwrap_or_default();
            cx.layout_child(i, Constraints::tight(all.size()));
            cx.place_child(i, all.origin());
            st.places.push(lines);
        }
        s
    }
    fn paint(&mut self, st: &mut LinkedState, cx: &mut PaintCx<S>) {
        let (o, c) = (cx.bounds().origin(), cx.env().tint_bar().alpha(0.18));
        for r in st.pressed.filter(|p| st.hover == Some(*p)).and_then(|i| st.places.get(i)).into_iter().flatten() {
            cx.scene.fill(r.translate(o).expand_xy(2.0, 0.0), 4.0, c);
        }
        Widget::<S>::paint(&mut self.text, &mut st.wrapped, cx);
        // They draw nothing, but learn where scrolling took them.
        cx.paint_children();
        for (i, lines) in st.places.iter().enumerate() {
            let child = cx.children[i].node.id;
            let on = cx.core.focus_visible && cx.core.focus == Some(child);
            let t = cx.core.ring(child, on, cx.reduces_motion());
            for r in lines.iter().filter(|_| t > 0.0) {
                // Narrow, to keep clear of the words around it.
                cx.scene.stroke(r.translate(o).expand_xy(2.5, 0.0), 5.0, 1.5, cx.env().ring().fade(t));
            }
        }
    }
    fn event(&mut self, st: &mut LinkedState, cx: &mut EventCx<S>, e: &Event) {
        let o = cx.bounds().origin();
        match e {
            _ if cx.is_disabled() => (st.hover, st.pressed) = (None, None),
            Event::PointerMove(p) => {
                let over = st.link_at(p.pos - o);
                if over != st.hover {
                    st.hover = over;
                    cx.request_frame();
                }
            }
            Event::PointerLeave => st.hover = None,
            Event::PointerDown(p) if p.button == PointerButton::Primary => {
                st.pressed = st.link_at(p.pos - o);
                st.hover = st.pressed;
                if st.pressed.is_some() {
                    cx.capture_pointer();
                    cx.stop();
                    cx.request_frame();
                }
            }
            Event::PointerUp(p) => {
                let on = st.link_at(p.pos - o);
                if let Some(i) = st.pressed.take().filter(|i| on == Some(*i)) {
                    cx.emit(&self.links[i].1);
                }
                cx.request_frame();
            }
            Event::PointerCancel => st.pressed = None,
            _ => {}
        }
    }
    fn access(&self, st: &LinkedState, cx: &AccessCx) -> Option<accesskit::Node> {
        // A link that is all there is speaks for itself.
        let whole = self.links.iter().any(|l| l.0 == (0..self.text.text.len()));
        if whole { None } else { Widget::<S>::access(&self.text, &st.wrapped, cx) }
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn cursor(&self, st: &LinkedState) -> Option<Cursor> {
        st.hover.map(|_| Cursor::Pointer)
    }
}
/// A link as the keyboard and screen readers see it. The text draws it and handles the pointer.
struct LinkPart<S: 'static> {
    label: String,
    action: Action<S>,
}
impl<S: 'static> Widget<S> for LinkPart<S> {
    type State = ();
    fn event(&mut self, _: &mut (), cx: &mut EventCx<S>, e: &Event) {
        match e {
            _ if cx.is_disabled() => {}
            Event::KeyDown(k) if k.is_activation() => {
                cx.stop();
                if !k.repeat {
                    cx.emit(&self.action);
                }
            }
            Event::Activate => cx.emit(&self.action),
            _ => {}
        }
    }
    fn access(&self, _: &(), cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = cx.node(accesskit::Role::Link, self.label.clone());
        n.add_action(accesskit::Action::Click);
        Some(n)
    }
    fn focusable(&self) -> bool {
        true
    }
}

/// Behind [`Text::selectable`]: a document that can only be read, laid out by the text it
/// stands for.
struct Selectable<S: 'static> {
    text: Text,
    ed: Editable<S>,
}
impl<S: 'static> Selectable<S> {
    fn new(text: Text) -> Self {
        let value = Binding { value: String::new(), set: None };
        let highlights = text.highlights.clone();
        // What the ellipsis stands for is only known at the end.
        let text = Text { cut_middle: false, ..text };
        Selectable { text, ed: Editable { display: true, highlights, ..Editable::new(value, true) } }
    }
}
#[derive(Default)]
struct SelectableState {
    wrapped: Wrapped,
    edit: EditState,
}
impl<S: 'static> Widget<S> for Selectable<S> {
    type State = SelectableState;
    fn build(&mut self, st: &mut SelectableState, cx: &mut BuildCx<S>) {
        st.edit.sync(&self.text.text, false, cx.now());
        st.edit.show_overlays(cx, &self.ed);
    }
    fn layout(&mut self, st: &mut SelectableState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let t = &mut self.text;
        let s = Widget::<S>::layout(t, &mut st.wrapped, cx, c);
        let opts = TextOptions { align: t.align, ..t.options(st.wrapped.0, cx.env()) };
        st.edit.display(t.resolve(cx.env()), &t.spans, opts);
        s
    }
    fn paint(&mut self, st: &mut SelectableState, cx: &mut PaintCx<S>) {
        let color = self.text.ink(cx.env());
        cx.scene.push_opacity(Text::opacity(cx.env()));
        st.edit.paint_display(cx, &self.ed, color);
        cx.scene.pop_opacity();
    }
    fn event(&mut self, st: &mut SelectableState, cx: &mut EventCx<S>, e: &Event) {
        st.edit.event(cx, e, &self.ed);
    }
    fn access(&self, st: &SelectableState, cx: &AccessCx) -> Option<accesskit::Node> {
        let mut n = Widget::<S>::access(&self.text, &st.wrapped, cx)?;
        st.edit.access(cx, &self.ed, &mut n);
        // With what an ellipsis stands for.
        n.set_value(self.text.text.clone());
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn cursor(&self, _: &SelectableState) -> Option<Cursor> {
        Some(Cursor::Text)
    }
}

/// Displays an icon from [`icons`](crate::icons).
#[must_use]
pub struct IconView {
    icon: Icon,
    size: Option<f32>,
    weight: f32,
    filled: bool,
    color: Option<Color>,
    emphasis: Emphasis,
}
/// An icon in the colour of the text around it.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App, cx: &ViewCx) -> impl View<App> {
/// icon(icons::HEART).filled().size(20.0).color(cx.theme.colors.pink)
/// # }
/// ```
pub fn icon(i: Icon) -> IconView {
    IconView { icon: i, size: None, weight: 2.0, filled: false, color: None, emphasis: Emphasis::Primary }
}
impl IconView {
    /// Width and height. The default follows the control size.
    pub fn size(mut self, s: f32) -> Self {
        self.size = Some(s);
        self
    }
    /// Stroke width on a 24-unit grid. The default is 2.
    pub fn weight(mut self, w: f32) -> Self {
        self.weight = w;
        self
    }
    /// Fills the outline. Works best with simple closed shapes such as hearts and stars.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }
    /// Overrides the colour, which otherwise is that of the text around it.
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    /// How much the icon stands out.
    pub fn emphasis(mut self, e: Emphasis) -> Self {
        self.emphasis = e;
        self
    }
    /// For icons that matter less.
    pub fn secondary(self) -> Self {
        self.emphasis(Emphasis::Secondary)
    }
}
impl_view!(IconView);
impl<S: 'static> Widget<S> for IconView {
    type State = ();
    fn layout(&mut self, _: &mut (), cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let s = self.size.unwrap_or(cx.env().size.icon_size());
        // Icons sit on the baseline with a small overhang, like capitals.
        cx.set_baseline(Some(s * 0.84));
        c.clamp(Size::square(s))
    }
    fn paint(&mut self, _: &mut (), cx: &mut PaintCx<S>) {
        let s = self.size.unwrap_or(cx.env().size.icon_size());
        let mut color = self.color.unwrap_or_else(|| self.emphasis.color(cx.env()));
        if cx.is_disabled() {
            color = color.fade(0.45);
        }
        let r = crate::Rect::from_center_size(cx.bounds().center(), Size::square(s));
        if self.filled {
            cx.scene.icon_filled(self.icon, r, self.weight, color);
        } else {
            cx.scene.icon(self.icon, r, self.weight, color);
        }
    }
}
