//! A list next to what is selected in it.

use std::rc::Rc;

use crate::view::wrap;
use crate::widgets::modifiers::EnvMod;
use crate::widgets::window::controls_lead;
use crate::{
    Action, Binding, BuildCx, Constraints, Cx, El, Env, LayoutCx, PageView, PaintCx, Point, Size, View, Widget,
    fixed_page, navigation_stack, pt, rect, size, toolbar,
};

/// With less room than this for both, only one is shown at a time.
const NARROW: f32 = 620.0;

/// A list and its detail page. Create one with [`list_detail`].
#[must_use]
pub struct ListDetail<S: 'static> {
    list: Option<PageView<S>>,
    detail: Option<PageView<S>>,
    back: Action<S>,
    empty: Option<El<S>>,
    list_width: f32,
    window_bar: bool,
}

/// Shows a list with the selected item next to it, as in apps for mail, notes and chats.
/// Where there is no room for both, the detail page slides over the list, with a button
/// back. That button runs `back`, which should clear the selection.
///
/// Put it into a [`split_view`](crate::split_view) for a layout with three columns.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { notes: Vec<Note>, selected: Option<usize> }
/// # struct Note { title: String }
/// # fn notes(app: &App) -> LazyList<App> { lazy_list(app.notes.len(), |app: &App, i| list_row(&app.notes[i].title)) }
/// # fn editor(_: &App, _: usize) -> El<App> { spacer() }
/// # fn view(app: &App) -> impl View<App> {
/// list_detail(
///     list_page("Notes", notes(app)),
///     app.selected.map(|i| scroll_page(&*app.notes[i].title, editor(app, i))),
///     |app: &mut App, _| app.selected = None,
/// )
/// # }
/// ```
pub fn list_detail<S: 'static>(
    list: PageView<S>,
    detail: Option<PageView<S>>,
    back: impl Fn(&mut S, &mut Cx) + 'static,
) -> ListDetail<S> {
    ListDetail { list: Some(list), detail, back: Rc::new(back), empty: None, list_width: 320.0, window_bar: false }
}
impl<S: 'static> ListDetail<S> {
    /// What to show in place of the detail page while nothing is selected.
    pub fn empty(mut self, v: impl View<S>) -> Self {
        self.empty = Some(v.el());
        self
    }
    /// Width of the list where both fit. The default is 320.
    pub fn list_width(mut self, w: f32) -> Self {
        self.list_width = w;
        self
    }
    /// Turns the toolbars at the top of the window into its title bar, whichever they
    /// are. See [`Toolbar::window_bar`](crate::Toolbar::window_bar).
    pub fn window_bar(mut self) -> Self {
        self.window_bar = true;
        self
    }
}
impl<S: 'static> View<S> for ListDetail<S> {
    fn el(self) -> El<S> {
        El::new(ListDetailBox(self))
    }
}

#[derive(Default)]
struct Arrangement {
    /// Unknown before the first layout.
    narrow: Option<bool>,
}

struct ListDetailBox<S: 'static>(ListDetail<S>);
impl<S: 'static> Widget<S> for ListDetailBox<S> {
    type State = Arrangement;
    fn build(&mut self, st: &mut Arrangement, cx: &mut BuildCx<S>) {
        let Some(mut list) = self.0.list.take() else { return };
        let mut detail = self.0.detail.take();
        let narrow = *st.narrow.get_or_insert(cx.window_size().w < NARROW);
        // Whether the window's buttons are above the list or above the detail page.
        let lead = controls_lead(cx.env());
        if self.0.window_bar {
            list.toolbar.window_bar |= narrow || lead;
            if let Some(d) = &mut detail {
                d.toolbar.window_bar |= narrow || !lead;
            }
        }
        if narrow {
            let back = self.0.back.clone();
            let path = vec![(); detail.is_some() as usize];
            let path = Binding::new(path, move |s: &mut S, p: Vec<()>, cx| {
                if p.is_empty() {
                    back(s, cx);
                }
            });
            // The path is only as long as there is a detail page.
            let detail = std::cell::Cell::new(detail);
            let page = move |_: &()| detail.take().unwrap_or_else(|| fixed_page("", ()));
            cx.children.push(navigation_stack(path, list, page).el());
            return;
        }
        let detail = detail.unwrap_or_else(|| {
            let mut bar = toolbar("").inline_title();
            bar.window_bar = self.0.window_bar && !lead;
            fixed_page(bar, self.0.empty.take().map(|e| e.center()))
        });
        let side = |v: PageView<S>, f: fn(&mut Env)| wrap(v, EnvMod(Rc::new(f)));
        cx.children.push(side(list, |e| e.safe_area.right = 0.0));
        cx.children.push(side(detail, |e| e.safe_area.left = 0.0));
    }
    fn layout(&mut self, st: &mut Arrangement, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        let own = c.biggest_or(size(960.0, 640.0));
        let area = cx.env().safe_area;
        let free = own.w - area.horizontal();
        let narrow = free < NARROW;
        if st.narrow.replace(narrow) != Some(narrow) {
            cx.request_rebuild();
        }
        if cx.child_count() < 2 {
            cx.layout_child(0, Constraints::tight(own));
            cx.place_child(0, Point::ZERO);
            return own;
        }
        let w = (area.left + self.0.list_width.clamp(120.0, (free * 0.5).max(120.0))).round();
        cx.layout_child(0, Constraints::tight(size(w, own.h)));
        cx.place_child(0, Point::ZERO);
        cx.layout_child(1, Constraints::tight(size((own.w - w).max(0.0), own.h)));
        cx.place_child(1, pt(w, 0.0));
        own
    }
    fn paint(&mut self, _: &mut Arrangement, cx: &mut PaintCx<S>) {
        cx.paint_children();
        if cx.child_count() == 2 {
            let (r, x, px) = (cx.bounds(), cx.child_bounds(1).x, 1.0 / cx.scale_factor());
            let line = cx.theme().colors.separator;
            cx.scene.fill(rect(x, r.y, px, r.h), 0.0, line);
        }
    }
}
