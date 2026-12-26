//! Text and icons.

use std::sync::Arc;

use super::editing::{EditState, Editable};
use crate::{
    AccessCx, Binding, BuildCx, Color, Constraints, Cursor, El, Env, Event, EventCx, Icon, LayoutCx, PaintCx, Size,
    TextAlign, TextLayout, TextOptions, TextSpan, TextStyle, Theme, View, Widget, impl_view, size,
};

/// A step in the type scale.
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
    pub fn style(self, t: &Theme) -> &TextStyle {
        let t = &t.type_;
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Emphasis {
    #[default]
    Primary,
    Secondary,
    Tertiary,
    Quaternary,
}
impl Emphasis {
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
        selectable: false,
        heading: false,
    }
}

macro_rules! roles {
    ($($f:ident $r:ident),+) => {
        $(pub fn $f(self) -> Self { self.role(TextRole::$r) })+
    };
}
impl Text {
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
    pub fn weight(mut self, w: f32) -> Self {
        self.weight = Some(w);
        self
    }
    pub fn bold(self) -> Self {
        self.weight(700.0)
    }
    pub fn medium(self) -> Self {
        self.weight(500.0)
    }
    pub fn semibold(self) -> Self {
        self.weight(600.0)
    }
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// Digits of equal width, so that changing numbers do not jitter.
    pub fn tabular(mut self) -> Self {
        self.tabular = true;
        self
    }
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    pub fn emphasis(mut self, e: Emphasis) -> Self {
        self.emphasis = e;
        self
    }
    pub fn secondary(self) -> Self {
        self.emphasis(Emphasis::Secondary)
    }
    pub fn tertiary(self) -> Self {
        self.emphasis(Emphasis::Tertiary)
    }
    pub fn text_align(mut self, a: TextAlign) -> Self {
        self.align = a;
        self
    }
    /// Cuts the text with an ellipsis after `n` lines.
    pub fn max_lines(mut self, n: usize) -> Self {
        self.max_lines = Some(n);
        self
    }
    pub fn single_line(self) -> Self {
        self.max_lines(1)
    }
    /// Overrides style and colour for parts of the text.
    pub fn spans(mut self, s: Vec<TextSpan>) -> Self {
        self.spans = s;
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
            (None, None, None) => env.theme.type_.body.clone(),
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
    fn ink(&self, env: &Env) -> Color {
        let c = self.color.unwrap_or_else(|| self.emphasis.color(env));
        if env.disabled { c.fade(0.45) } else { c }
    }
}
impl<S: 'static> View<S> for Text {
    fn el(self) -> El<S> {
        if self.selectable { El::new(Selectable::new(self)) } else { El::new(self) }
    }
}

#[derive(Default)]
pub struct Wrapped {
    /// The width text was last wrapped at.
    width: Option<f32>,
    /// Keeps the text in the cache while it is out of sight and not painted.
    _layout: Option<Arc<TextLayout>>,
}
impl<S: 'static> Widget<S> for Text {
    type State = Wrapped;
    fn layout(&mut self, st: &mut Wrapped, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let style = self.resolve(cx.env());
        let max_width = c.max.w.is_finite().then_some(c.max.w);
        let direction = Some(cx.env().direction);
        let mut opts = TextOptions { max_width, max_lines: self.max_lines, direction, ..Default::default() };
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
        cx.set_baseline(Some(l.baseline()));
        let size = c.clamp(size(w, l.size().h.ceil()));
        *st = Wrapped { width: opts.max_width, _layout: Some(l) };
        size
    }
    fn paint(&mut self, st: &mut Wrapped, cx: &mut PaintCx<S>) {
        let style = self.resolve(cx.env());
        let (max_lines, direction) = (self.max_lines, Some(cx.env().direction));
        let opts = TextOptions { max_width: st.width, align: self.align, max_lines, direction, ..Default::default() };
        let l = cx.text_system().borrow_mut().layout_rich(&self.text, &style, &self.spans, opts);
        let at = cx.bounds().origin();
        let color = self.ink(cx.env());
        cx.scene.text(&l, at, color);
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

/// Behind [`Text::selectable`]: a document that can only be read, laid out by the text it
/// stands for.
struct Selectable<S: 'static> {
    text: Text,
    ed: Editable<S>,
}
impl<S: 'static> Selectable<S> {
    fn new(text: Text) -> Self {
        let value = Binding { value: String::new(), set: None };
        Selectable { text, ed: Editable { display: true, ..Editable::new(value, true) } }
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
        let direction = Some(cx.env().direction);
        let (max_width, align, max_lines) = (st.wrapped.width, t.align, t.max_lines);
        let opts = TextOptions { max_width, align, max_lines, direction, ..Default::default() };
        st.edit.display(t.resolve(cx.env()), &t.spans, opts);
        s
    }
    fn paint(&mut self, st: &mut SelectableState, cx: &mut PaintCx<S>) {
        let color = self.text.ink(cx.env());
        st.edit.paint_display(cx, &self.ed, color);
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
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
    pub fn emphasis(mut self, e: Emphasis) -> Self {
        self.emphasis = e;
        self
    }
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
