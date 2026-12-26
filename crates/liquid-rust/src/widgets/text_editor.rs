//! Multi-line text input.

use std::rc::Rc;

use super::editing::{EditState, Editable, control_height, editable_builders, paint_surface};
use crate::{
    AccessCx, Animated, Binding, BuildCx, Constraints, Cursor, Cx, El, Event, EventCx, Insets, LayoutCx, PaintCx, Size,
    Spring, TextAlign, TextFieldStyle, TextSpan, TextStyle, View, Widget, size,
};

/// Edits text with several lines. Create one with [`text_editor`].
#[must_use]
pub struct TextEditor<S: 'static> {
    ed: Editable<S>,
    radius: Option<f32>,
    min_lines: usize,
    max_lines: usize,
    padding: Option<Insets>,
    spans: Vec<TextSpan>,
}

/// Edits text with several lines, wrapped to the width of the editor.
///
/// It grows with its content, up to [`max_lines`](TextEditor::max_lines) or the space
/// it is offered, and then scrolls. With [`View::height`] or
/// [`View::flex`] the size is fixed from the start.
///
/// Give editors for different documents different [keys](crate::View::key), so that each
/// has its own caret and undo history.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { note: String }
/// # fn view(app: &App) -> impl View<App> {
/// text_editor(bind!(app.note)).placeholder("Write something").max_lines(12)
/// # }
/// ```
pub fn text_editor<S: 'static>(value: impl Into<Binding<S, String>>) -> TextEditor<S> {
    TextEditor {
        ed: Editable::new(value.into(), true),
        radius: None,
        min_lines: 3,
        max_lines: usize::MAX,
        padding: None,
        spans: Vec::new(),
    }
}
impl<S: 'static> View<S> for TextEditor<S> {
    fn el(self) -> El<S> {
        El::new(Editor(self))
    }
}

impl<S: 'static> TextEditor<S> {
    editable_builders!();

    /// Height while there is little text. The default is 3.
    pub fn min_lines(mut self, n: usize) -> Self {
        self.min_lines = n;
        self
    }
    /// Scrolls instead of growing beyond this many lines.
    pub fn max_lines(mut self, n: usize) -> Self {
        self.max_lines = n;
        self
    }
    /// Space between the edge and the text, which scrolls with the text.
    pub fn content_padding(mut self, i: impl Into<Insets>) -> Self {
        self.padding = Some(super::stack::insets(i));
        self
    }
    /// Styles parts of the text, such as headings in Markdown or the words of a programming
    /// language. The app finds them again after every change; only paragraphs in which
    /// something is different are laid out again.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { note: String }
    /// # fn view(app: &App, cx: &ViewCx) -> impl View<App> {
    /// let title = app.note.lines().next().map_or(0, str::len);
    /// let style = cx.theme.typography.title2.clone();
    /// text_editor(bind!(app.note)).spans([TextSpan { range: 0..title, style, color: None }])
    /// # }
    /// ```
    pub fn spans(mut self, spans: impl IntoIterator<Item = TextSpan>) -> Self {
        self.spans = spans.into_iter().collect();
        self.spans.sort_by_key(|s| s.range.start);
        self
    }
    /// Lets the Tab key insert `indent`, such as `"\t"` or four spaces, and Shift-Tab
    /// remove it. New lines are indented like the one before. After Escape, Tab moves
    /// focus, as it does without this.
    pub fn tab_inserts(mut self, indent: impl Into<String>) -> Self {
        self.ed.indent = Some(indent.into());
        self
    }

    fn insets(&self) -> Insets {
        self.padding.unwrap_or(match self.ed.surface {
            TextFieldStyle::Plain => Insets::ZERO,
            _ => Insets::xy(12.0, 9.0),
        })
    }
}

#[derive(Default)]
struct EditorState {
    edit: EditState,
    focus: Animated<f32>,
    hover: Animated<f32>,
}

/// The widget behind [`TextEditor`]. Separate, so that its state stays private.
struct Editor<S: 'static>(TextEditor<S>);
impl<S: 'static> Widget<S> for Editor<S> {
    type State = EditorState;

    fn build(&mut self, st: &mut EditorState, cx: &mut BuildCx<S>) {
        st.edit.sync(&self.0.ed.value, false, cx.now());
        st.edit.adopt(&self.0.ed);
        st.edit.show_overlays(cx, &self.0.ed);
    }

    fn layout(&mut self, st: &mut EditorState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let i = self.0.insets();
        let w = if c.max.w.is_finite() { c.max.w } else { c.min.w.max(320.0) };
        let (style, direction) = (self.0.ed.font(cx.env(), cx.scale_factor()), cx.env().direction);
        let (lh, sys) = (style.size * style.line_height, cx.text_system());
        let sys = &mut *sys.borrow_mut();
        st.edit.wrap_at((w - i.horizontal()).max(0.0), style, self.0.ed.align, direction);
        let doc = st.edit.doc_mut();
        doc.set_spans(&self.0.spans);
        let lines = |n: usize| lh * n as f32 + i.vertical();
        let max = c.max.h.min(lines(self.0.max_lines).max(lines(1)));
        let mut h = c.min.h;
        if c.min.h < c.max.h {
            doc.measure_to(sys, max);
            h = (doc.height() + i.vertical()).min(max).max(lines(self.0.min_lines).min(max));
            if self.0.ed.surface != TextFieldStyle::Plain {
                h = h.max(control_height(cx.env(), lh));
            }
        }
        let first = doc.layout(sys, 0).baseline();
        cx.set_baseline(Some(i.top + first));
        c.clamp(size(w, h.ceil()))
    }

    fn paint(&mut self, st: &mut EditorState, cx: &mut PaintCx<S>) {
        let env = cx.env().clone();
        let r = cx.bounds();
        let hovered = cx.is_hovered() && self.0.ed.is_editable();
        let focus = cx.animate(&mut st.focus, cx.is_focused() as u8 as f32, Spring::FADE);
        let hover = cx.animate(&mut st.hover, hovered as u8 as f32, Spring::QUICK);
        let radius = self.0.radius.unwrap_or(12.0);
        cx.scene.push_opacity(if env.disabled { 0.42 } else { 1.0 });
        paint_surface(cx, self.0.ed.surface, r, radius, (focus, hover, 0.0));
        let plain = self.0.ed.surface == TextFieldStyle::Plain;
        cx.scene.push_clip(r, if plain { 0.0 } else { radius });
        st.edit.paint(cx, &self.0.ed, r, self.0.insets());
        st.edit.scroll.paint_bars(cx, r, bar_inset(plain, radius));
        cx.scene.pop_clip();
        cx.scene.pop_opacity();
    }

    fn event(&mut self, st: &mut EditorState, cx: &mut EventCx<S>, e: &Event) {
        let r = cx.bounds();
        if let Event::Wheel(w) = e {
            if st.edit.wheel(w, cx.now()) {
                cx.stop();
                cx.request_frame();
            }
            return;
        }
        let plain = self.0.ed.surface == TextFieldStyle::Plain;
        if st.edit.scroll.bar_event(cx, e, r, bar_inset(plain, self.0.radius.unwrap_or(12.0))) {
            return;
        }
        if let Event::ScrollIntoView(target) = e {
            let own = cx.is_own_place(*target);
            if own && r.h > cx.window_size().h / 2.0 {
                // Focus on a tall editor should lead to the caret, not to its first line.
                cx.stop();
                return st.edit.reveal_caret(cx);
            }
            if !own && st.edit.reveal(cx.node.to_window(*target)) {
                // A line that a screen reader is about to read.
                cx.stop();
                return cx.request_frame();
            }
        }
        st.edit.event(cx, e, &self.0.ed);
    }

    fn access(&self, st: &EditorState, cx: &AccessCx) -> Option<accesskit::Node> {
        let label = if self.0.ed.label.is_empty() { &self.0.ed.placeholder } else { &self.0.ed.label };
        let mut n = cx.node(accesskit::Role::MultilineTextInput, label.clone());
        st.edit.access(cx, &self.0.ed, &mut n);
        self.0.ed.describe(&mut n);
        Some(n)
    }
    fn hit_test(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
    fn is_coasting(&self, st: &EditorState) -> bool {
        st.edit.scroll.is_coasting()
    }
    fn cursor(&self, st: &EditorState) -> Option<Cursor> {
        st.edit.cursor()
    }
}

/// Keeps the scroll indicator out of the rounded corners.
fn bar_inset(plain: bool, radius: f32) -> Insets {
    let i = if plain { 0.0 } else { (radius * 0.5).min(10.0) };
    Insets::new(i, 0.0, i, 0.0)
}
