//! The [`View`] trait: everything that can be turned into an element, and the
//! modifiers that work on all of them.

use std::fmt;
use std::hash::Hash;
use std::path::PathBuf;
use std::rc::Rc;

use crate::el::{Action, Align, El, OnChange};
use crate::overlay::key_of;
use crate::widgets::dialog::{Modal, Presenter, Tooltip};
use crate::widgets::drag::{Draggable, DropColumn, Part, Target, drop_zone, source};
use crate::widgets::menu::{ContextMenu, Picker};
use crate::widgets::modifiers::*;
use crate::widgets::navigation::BottomBar;
use crate::widgets::palette::{self, CommandPalette};
use crate::*;

/// Anything that can appear in an interface.
///
/// Implemented by [`El`], all built-in components, strings (as body text), `Option`
/// (nothing if `None`) and `()`. Modifiers wrap the view, so their order matters:
/// `.padding(8.0).background(c, 6.0)` pads inside the background.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a view",
    label = "cannot be shown",
    note = "numbers become text with `text(n.to_string())`",
    note = "several views need a container: `row((a, b))` or `column(items.iter().map(..))`",
    note = "branches of different types become one with `.el()`"
)]
pub trait View<S: 'static>: Sized {
    /// The element for the view. Call it where views of different types have to become one,
    /// such as at the end of a view function.
    fn el(self) -> El<S>;

    /// Gives the element an identity that does not depend on its position, so that it
    /// keeps its state when siblings are added, removed or reordered. Also makes it a
    /// target for [`Cx::focus`].
    fn key(self, k: impl Hash) -> El<S> {
        let mut e = self.el();
        e.key = Some(key_of(k));
        e
    }
    /// Takes a share of the free space in a row or column.
    fn flex(self, share: f32) -> El<S> {
        let mut e = self.el();
        e.flex = or_none(share);
        e
    }
    /// Overrides the cross-axis alignment of the surrounding row or column.
    fn align(self, a: Align) -> El<S> {
        let mut e = self.el();
        e.align = Some(a);
        e
    }

    /// Accepts one number, `(horizontal, vertical)` or `(top, right, bottom, left)`.
    fn padding(self, i: impl Into<Insets>) -> El<S> {
        El { shape: None, ..wrap(self, Padding(insets(i))) }
    }
    /// Makes the view exactly this wide.
    fn width(self, w: f32) -> El<S> {
        wrap(self, Frame { min_w: Some(w), max_w: Some(w), ..Default::default() })
    }
    /// Makes the view exactly this high.
    fn height(self, h: f32) -> El<S> {
        wrap(self, Frame { min_h: Some(h), max_h: Some(h), ..Default::default() })
    }
    /// Makes the view exactly this large.
    fn size(self, w: f32, h: f32) -> El<S> {
        wrap(self, Frame { min_w: Some(w), max_w: Some(w), min_h: Some(h), max_h: Some(h), ..Default::default() })
    }
    /// Makes the view at least this wide.
    fn min_width(self, w: f32) -> El<S> {
        wrap(self, Frame { min_w: Some(w), ..Default::default() })
    }
    /// Makes the view at most this wide.
    fn max_width(self, w: f32) -> El<S> {
        wrap(self, Frame { max_w: Some(w), ..Default::default() })
    }
    /// Makes the view at least this high.
    fn min_height(self, h: f32) -> El<S> {
        wrap(self, Frame { min_h: Some(h), ..Default::default() })
    }
    /// Makes the view at most this high.
    fn max_height(self, h: f32) -> El<S> {
        wrap(self, Frame { max_h: Some(h), ..Default::default() })
    }
    /// Takes all the width it is offered.
    fn fill_width(self) -> El<S> {
        wrap(self, Frame { fill_w: true, ..Default::default() })
    }
    /// Takes all the height it is offered.
    fn fill_height(self) -> El<S> {
        wrap(self, Frame { fill_h: true, ..Default::default() })
    }
    /// Takes all the space it is offered.
    fn fill(self) -> El<S> {
        wrap(self, Frame { fill_w: true, fill_h: true, ..Default::default() })
    }
    /// Takes all the space it is offered and centres the view in it.
    fn center(self) -> El<S> {
        self.position_in(Align::Center, Align::Center)
    }
    /// Takes all the space it is offered and places the view in it.
    fn position_in(self, horizontal: Align, vertical: Align) -> El<S> {
        El { shape: None, ..wrap(self, Position { h: horizontal, v: vertical }) }
    }

    /// Floats `bar` above the bottom of the view, such as a player, a field for writing
    /// messages or a line of totals. Content passes beneath it, and pages such as
    /// [`scroll_page`](crate::scroll_page) come to rest clear of it. For other content there
    /// is [`safe_area`](crate::safe_area()). `bar` can be an `Option`, so that the page keeps
    /// its place when the bar comes or goes.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { songs: Vec<String> }
    /// # fn player(_: &App) -> El<App> { spacer() }
    /// # fn view(app: &App) -> impl View<App> {
    /// list_page("Songs", lazy_list(app.songs.len(), |app: &App, i| list_row(&app.songs[i])))
    ///     .bottom_bar(player(app).glass(Corners::CAPSULE).padding(12.0))
    /// # }
    /// ```
    fn bottom_bar(self, bar: impl View<S>) -> El<S> {
        let inner = self.el();
        let (key, flex, align) = (inner.key, inner.flex, inner.align);
        let mut e = El::with_children(BottomBar, vec![inner, bar.el()]);
        (e.key, e.flex, e.align) = (key, flex, align);
        e
    }

    /// Fills the area behind the view with a colour or gradient.
    fn background(self, p: impl Into<Paint>, radius: impl Into<Corners>) -> El<S> {
        self.decor(Decor::new(radius).fill(p))
    }
    /// Draws a line around the view, just inside its edge.
    fn border(self, width: f32, c: Color, radius: impl Into<Corners>) -> El<S> {
        self.decor(Decor::new(radius).border(width, c))
    }
    /// Draws a fill, border, shadow or glass behind the view, and can clip to it.
    fn decor(self, d: Decor) -> El<S> {
        let shape = Some(d.radius());
        El { shape, ..wrap(self, d) }
    }
    /// Puts the view on everyday glass.
    fn glass(self, radius: impl Into<Corners>) -> El<S> {
        self.decor(Decor::new(radius).glass(GlassKind::Regular))
    }
    /// Puts the view on a custom glass.
    fn glass_style(self, s: GlassStyle, radius: impl Into<Corners>) -> El<S> {
        self.decor(Decor::new(radius).glass(GlassKind::Custom(s)))
    }
    /// Cuts off everything outside a rounded rectangle.
    fn clip(self, radius: f32) -> El<S> {
        self.decor(Decor::new(radius).clip())
    }
    /// Makes the view translucent: 0 is invisible, 1 is the usual.
    fn opacity(self, o: f32) -> El<S> {
        wrap(self, Opacity(o))
    }
    /// Moves the view without affecting layout.
    fn offset(self, x: f32, y: f32) -> El<S> {
        wrap(self, Offset(Point::new(x, y)))
    }

    /// Runs `f` when the view is clicked or tapped. Prefer a
    /// [`button`](crate::button()) for anything that is one.
    ///
    /// Unless there are controls inside, the Tab key, Space and Enter work as well, and
    /// screen readers present the view as a button with the text it contains.
    fn on_tap(self, f: impl Fn(&mut S, &mut Cx) + 'static) -> El<S> {
        wrap(self, Tap { action: Rc::new(f), clicks: 1 })
    }
    /// Runs `f` on a double click. As with [`on_tap`](View::on_tap), Space, Enter and screen
    /// readers get here too, unless there are controls inside. In the row of a list they
    /// belong to the list: use `on_activate` there.
    fn on_double_tap(self, f: impl Fn(&mut S, &mut Cx) + 'static) -> El<S> {
        wrap(self, Tap { action: Rc::new(f), clicks: 2 })
    }
    /// Runs `f` when the pointer enters (`true`) or leaves (`false`).
    fn on_hover(self, f: impl Fn(&mut S, bool, &mut Cx) + 'static) -> El<S> {
        wrap(self, Hover(Rc::new(f)))
    }
    /// Runs `f` with the files that are dropped on the window, and lights up while they are
    /// held over it. Systems do not tell where in the window they are, so have one such view
    /// at a time. Not all systems have this at all: see the table in `docs/platforms.md`. So
    /// offer another way too, such as a button that opens a file dialog.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { photos: Vec<std::path::PathBuf> }
    /// # fn album(_: &App) -> El<App> { spacer() }
    /// # fn view(app: &App) -> impl View<App> {
    /// album(app).on_files_dropped(|app: &mut App, files, _| app.photos.extend(files))
    /// # }
    /// ```
    fn on_files_dropped(self, f: impl Fn(&mut S, Vec<PathBuf>, &mut Cx) + 'static) -> El<S> {
        wrap(self, DropFiles(Rc::new(f)))
    }
    /// Lets the user drag the view to one with [`on_drop`](View::on_drop) for the same type
    /// of `value`, which can be a card to another column, a photo to an album or a colour to a
    /// swatch. A mouse drags at once, a finger after resting for a moment, and Escape gives up.
    /// Whatever can be scrolled scrolls when the pointer comes near its edge.
    ///
    /// Not everyone can drag. Offer the same in another way too, for instance in a
    /// [`context_menu`](View::context_menu), which also opens with the keyboard and which
    /// screen readers find.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { cards: Vec<Card> }
    /// # #[derive(Clone)] struct Card { id: u32, title: String, done: bool }
    /// #[derive(Clone)]
    /// struct CardId(u32);
    ///
    /// fn pile(app: &App, done: bool) -> El<App> {
    ///     let cards = app.cards.iter().filter(|c| c.done == done);
    ///     let cards = cards.map(|c| card(text(&c.title)).draggable(CardId(c.id)).key(c.id));
    ///     column(cards.collect::<Vec<_>>()).gap(8.0).fill().on_drop(move |app: &mut App, CardId(id), _| {
    ///         app.cards.iter_mut().filter(|c| c.id == id).for_each(|c| c.done = done);
    ///     })
    /// }
    /// ```
    fn draggable<T: Clone + 'static>(self, value: T) -> El<S> {
        El { part: Some(source(move |_| value.clone(), |_, _| None)), ..wrap(self, Draggable) }
    }
    /// Like [`draggable`](View::draggable), for what is only known when the drag begins, such
    /// as everything that is selected. `preview` shows it next to the pointer in place of the
    /// view itself. Keep it small, so that people see where they are going.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { songs: Vec<Song>, selected: std::collections::HashSet<u32> }
    /// # struct Song { id: u32, title: String }
    /// # impl App { fn with_selection(&self, id: u32) -> Vec<u32> { vec![id] } }
    /// # fn view(app: &App) -> impl View<App> {
    /// lazy_list(app.songs.len(), |app: &App, i| {
    ///     let id = app.songs[i].id;
    ///     list_row(&app.songs[i].title).draggable_with(
    ///         move |app: &App| app.with_selection(id),
    ///         |_, ids| label(icons::MUSIC, format!("{} songs", ids.len())),
    ///     )
    /// })
    /// # }
    /// ```
    fn draggable_with<T: 'static, V: View<S>>(
        self,
        value: impl Fn(&S) -> T + 'static,
        preview: impl Fn(&S, &T) -> V + 'static,
    ) -> El<S> {
        let part = source(value, move |app, v| Some(preview(app, v).el()));
        El { part: Some(part), ..wrap(self, Draggable) }
    }
    /// Runs `f` with what was dragged here from a [`draggable`](View::draggable) view, if it
    /// is of the type that `f` takes. The view lights up while it would take something.
    /// Of several around each other, the innermost gets it.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { background: Color }
    /// # fn view(app: &App) -> impl View<App> {
    /// let colors = [Color::hex(0xFF9500), Color::hex(0x34C759)];
    /// let palette = colors.map(|c| gap(28.0).background(c, 8.0).draggable(c));
    /// let page = text("Drop a colour here").center().background(app.background, 16.0);
    /// column((row(palette), page.on_drop(|app: &mut App, c: Color, _| app.background = c)))
    /// # }
    /// ```
    fn on_drop<T: Clone + 'static>(self, f: impl Fn(&mut S, T, &mut Cx) + 'static) -> El<S> {
        self.on_drop_if(|_, _: &T| true, f)
    }
    /// Like [`on_drop`](View::on_drop), but only takes what `accepts` says. The rest goes to
    /// the views around this one, or back to where it came from.
    fn on_drop_if<T: Clone + 'static>(
        self,
        accepts: impl Fn(&S, &T) -> bool + 'static,
        f: impl Fn(&mut S, T, &mut Cx) + 'static,
    ) -> El<S> {
        drop_zone(self.el(), Target::new(accepts, Rc::new(f)))
    }
    /// Like [`on_drop`](View::on_drop), for a column whose children are in an order. A line
    /// shows where the thing would go, and `f` also gets the number of children before that
    /// place. One that comes from the same column is not counted, so take it out first and
    /// then put it in.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # #[derive(Clone)] struct TaskId(u32);
    /// # struct Task { id: u32, title: String }
    /// # struct App { tasks: Vec<Task> }
    /// # fn view(app: &App) -> impl View<App> {
    /// let tasks = app.tasks.iter().map(|t| card(text(&t.title)).draggable(TaskId(t.id)).key(t.id));
    /// column(tasks.collect::<Vec<_>>()).gap(8.0).on_drop_between(|app: &mut App, TaskId(id), to, _| {
    ///     if let Some(from) = app.tasks.iter().position(|t| t.id == id) {
    ///         let task = app.tasks.remove(from);
    ///         app.tasks.insert(to, task);
    ///     }
    /// })
    /// # }
    /// ```
    fn on_drop_between<T: Clone + 'static>(self, f: impl Fn(&mut S, T, usize, &mut Cx) + 'static) -> El<S> {
        El { part: Some(Part::Target(Rc::new(Target::between(f)))), ..wrap(self, DropColumn) }
    }
    /// Runs `f` when the shortcut, such as `"cmd+s"`, is pressed while the view exists.
    ///
    /// # Panics
    ///
    /// If the shortcut cannot be parsed. See [`Shortcut::parse`].
    fn shortcut(self, s: &str, f: impl Fn(&mut S, &mut Cx) + 'static) -> El<S> {
        let s = Shortcut::parse(s).unwrap_or_else(|| panic!("invalid shortcut {s:?}"));
        wrap(self, OnShortcut(s, Rc::new(f)))
    }
    /// For decoration: the pointer reaches what is beneath, and screen readers skip the view.
    /// An [`avatar`](crate::avatar) next to the name it stands for is an example.
    fn ignore_pointer(self) -> El<S> {
        wrap(self, Inert)
    }
    /// Blurs and tints what is behind the view towards one edge, so that content can
    /// scroll beneath a bar without a hard line.
    fn edge_blur(self, e: Edge) -> El<S> {
        wrap(self, EdgeFade(e))
    }

    /// Pales controls inside the view and keeps them from being used. `false` does not enable
    /// what is disabled further out.
    fn disabled(self, d: bool) -> El<S> {
        wrap(self, EnvMod(Rc::new(move |e| e.disabled |= d)))
    }
    /// Makes everything inside the view light or dark, whatever the rest of the window is.
    /// Useful for controls over a photo or video.
    fn appearance(self, a: crate::Appearance) -> El<S> {
        wrap(self, EnvMod(Rc::new(move |e| e.set_appearance(a))))
    }
    /// Which way everything inside the view runs. Set it for the whole app with
    /// [`App::direction`](crate::App::direction) or [`Cx::set_direction`], and for single
    /// views where they differ, such as playback controls, which look the same everywhere.
    ///
    /// Right to left means that rows start at the right, and that whatever is said to be at
    /// the left is at the right and the other way round: insets, offsets, edges, corners and
    /// also the arrow keys. Icons that point somewhere are turned round. Text in any language
    /// reads as it always does.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App;
    /// # impl App { fn seek(&mut self, _: f32) {} fn play(&mut self) {} }
    /// # fn view(app: &App) -> impl View<App> {
    /// row((
    ///     icon_button(icons::REWIND, "Back").on_press(|app: &mut App, _| app.seek(-10.0)),
    ///     icon_button(icons::PLAY, "Play").on_press(|app: &mut App, _| app.play()),
    ///     icon_button(icons::FAST_FORWARD, "Forward").on_press(|app: &mut App, _| app.seek(10.0)),
    /// ))
    /// .direction(LayoutDirection::LeftToRight)
    /// # }
    /// ```
    fn direction(self, d: crate::LayoutDirection) -> El<S> {
        wrap(self, EnvMod(Rc::new(move |e| e.direction = d)))
    }
    /// Colour of prominent controls inside the view. Every control uses the same shade of it,
    /// the one that [`Theme::fill_color`](crate::Theme::fill_color) gives.
    fn tint(self, c: Color) -> El<S> {
        wrap(self, EnvMod(Rc::new(move |e| e.tint = e.theme.fill_color(c).0)))
    }
    /// Colour of text and icons inside the view, such as that of
    /// [`Theme::fill_color`](crate::Theme::fill_color) on the accent colour. Where it could not be
    /// read, such as white on a white card, text keeps the colour of the theme.
    fn foreground(self, c: Color) -> El<S> {
        wrap(self, EnvMod(Rc::new(move |e| e.foreground = Some(c))))
    }
    /// Default text style inside the view.
    fn font(self, s: TextStyle) -> El<S> {
        wrap(self, EnvMod(Rc::new(move |e| e.font = Some(s.clone()))))
    }
    /// Makes all controls inside the view smaller or larger.
    fn control_size(self, s: ControlSize) -> El<S> {
        wrap(self, EnvMod(Rc::new(move |e| e.size = s)))
    }
    /// Describes the view to screen readers as one unit with this label. Of what is inside,
    /// they only find controls. What is a control itself, or becomes one with
    /// [`on_tap`](View::on_tap), is called by the label in either order.
    fn access_label(self, l: impl Into<String>) -> El<S> {
        wrap(self, AccessLabel(l.into()))
    }

    /// Opens a menu on a right click, a long press, or the menu key (or Shift-F10)
    /// while keyboard focus is inside the view. The innermost view with a menu wins. The Tab
    /// key stops at a view that has no controls inside, where Enter and Space open the menu.
    fn context_menu(self, m: Menu<S>) -> El<S> {
        wrap(self, ContextMenu { menu: m, touch: true })
    }
    /// Explains the view when the pointer rests on it. Buttons without words show their label
    /// by themselves.
    fn tooltip(self, t: impl Into<String>) -> El<S> {
        wrap(self, Tooltip::new(t.into()))
    }
    /// Shows a sheet while `open` is true: a card in the middle of wide windows, and a
    /// panel at the bottom of narrow ones that can be dragged away.
    ///
    /// `dismissed` runs when the user wants to close it and has to change the app's
    /// state accordingly. `content` is only called while the sheet is open and returns
    /// an [`El`], or a [`sheet`](crate::sheet()) with more settings.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { editing: bool }
    /// # fn editor(_: &App) -> El<App> { spacer() }
    /// # fn view(app: &App) -> impl View<App> {
    /// # let page = text("Profile");
    /// page.sheet(app.editing, |app: &mut App, _| app.editing = false, || editor(app))
    /// # }
    /// ```
    fn sheet<C: Into<Sheet<S>>>(
        self,
        open: bool,
        dismissed: impl Fn(&mut S, &mut Cx) + 'static,
        content: impl FnOnce() -> C,
    ) -> El<S> {
        present(self, open.then(|| Modal::Sheet(content().into())), dismissed)
    }
    /// Like [`sheet`](View::sheet), open while there is an item to show in it.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { selected: Option<Photo> }
    /// # struct Photo;
    /// # fn details(_: &Photo) -> El<App> { spacer() }
    /// # fn view(app: &App) -> impl View<App> {
    /// # let list = text("Photos");
    /// list.sheet_for(app.selected.as_ref(), |app: &mut App, _| app.selected = None, |photo| details(photo))
    /// # }
    /// ```
    fn sheet_for<T, C: Into<Sheet<S>>>(
        self,
        item: Option<T>,
        dismissed: impl Fn(&mut S, &mut Cx) + 'static,
        content: impl FnOnce(T) -> C,
    ) -> El<S> {
        present(self, item.map(|i| Modal::Sheet(content(i).into())), dismissed)
    }
    /// Shows a small panel that points at this view while `open` is true. `content`
    /// returns an [`El`], or a [`popover`](crate::popover()) with more settings.
    fn popover<C: Into<Popover<S>>>(
        self,
        open: bool,
        dismissed: impl Fn(&mut S, &mut Cx) + 'static,
        content: impl FnOnce() -> C,
    ) -> El<S> {
        present(self, open.then(|| Modal::Popover(content().into())), dismissed)
    }
    /// Lets the user find everything the app can do by typing, after pressing Cmd+K, or
    /// Ctrl+K on Windows and Linux. `open` says whether the panel for it is there, so that a
    /// button can open it as well. See [`command_palette`](crate::command_palette()).
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { finding: bool }
    /// # fn menus(app: &App) -> [(&'static str, Menu<App>); 1] { [("File", menu([menu_item("New")]))] }
    /// # fn view(app: &App) -> impl View<App> {
    /// let find = icon_button(icons::SEARCH, "Find a command").on_press(|app: &mut App, _| app.finding = true);
    /// find.command_palette(bind!(app.finding), command_palette(menus(app)))
    /// # }
    /// ```
    fn command_palette(self, open: impl Into<Binding<S, bool>>, palette: CommandPalette<S>) -> El<S> {
        palette::present(self, open.into(), palette)
    }
    /// Interrupts the user with a question or message while `open` is true.
    /// `dismissed` runs for every way of closing it, after the button's own action.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # struct App { asking: bool }
    /// # impl App { fn delete(&mut self) {} }
    /// # fn view(app: &App) -> impl View<App> {
    /// # let page = text("Photo");
    /// page.alert(app.asking, |app: &mut App, _| app.asking = false, || {
    ///     dialog("Delete?").destructive_action("Delete", |app: &mut App, _| app.delete()).cancel("Cancel")
    /// })
    /// # }
    /// ```
    fn alert(
        self,
        open: bool,
        dismissed: impl Fn(&mut S, &mut Cx) + 'static,
        dialog: impl FnOnce() -> Dialog<S>,
    ) -> El<S> {
        present(self, open.then(|| Modal::Alert(dialog())), dismissed)
    }
    /// Like [`alert`](View::alert), open while there is an item to ask about.
    fn alert_for<T>(
        self,
        item: Option<T>,
        dismissed: impl Fn(&mut S, &mut Cx) + 'static,
        dialog: impl FnOnce(T) -> Dialog<S>,
    ) -> El<S> {
        present(self, item.map(|i| Modal::Alert(dialog(i))), dismissed)
    }
    /// Offers choices about something the user just did: next to this view in wide
    /// windows, at the bottom of narrow ones. Unlike an alert it goes away when the
    /// user clicks elsewhere.
    fn action_sheet(
        self,
        open: bool,
        dismissed: impl Fn(&mut S, &mut Cx) + 'static,
        dialog: impl FnOnce() -> Dialog<S>,
    ) -> El<S> {
        present(self, open.then(|| Modal::ActionSheet(dialog())), dismissed)
    }
}

fn present<S: 'static>(
    v: impl View<S>,
    modal: Option<Modal<S>>,
    dismissed: impl Fn(&mut S, &mut Cx) + 'static,
) -> El<S> {
    wrap(v, Presenter { modal, dismissed: Rc::new(dismissed) })
}

pub(crate) fn wrap<S: 'static>(v: impl View<S>, w: impl crate::Widget<S>) -> El<S> {
    let inner = v.el();
    // Wrapping must not hide how the view wants to be laid out or found.
    let (key, flex, align, shape) = (inner.key, inner.flex, inner.align, inner.shape);
    El { key, flex, align, shape, wraps: true, ..El::with_children(w, vec![inner]) }
}

impl<S: 'static> View<S> for El<S> {
    fn el(self) -> El<S> {
        self
    }
}
impl<S: 'static> View<S> for &str {
    fn el(self) -> El<S> {
        crate::text(self).el()
    }
}
impl<S: 'static> View<S> for String {
    fn el(self) -> El<S> {
        crate::text(self).el()
    }
}
impl<S: 'static> View<S> for &String {
    fn el(self) -> El<S> {
        crate::text(self).el()
    }
}
impl<S: 'static> View<S> for () {
    fn el(self) -> El<S> {
        let mut e = El::new(Empty);
        e.absent = true;
        e
    }
}
impl<S: 'static, V: View<S>> View<S> for Option<V> {
    fn el(self) -> El<S> {
        match self {
            Some(v) => v.el(),
            None => ().el(),
        }
    }
}

/// Implements [`View`] for widgets, so that modifiers can be called on them directly.
///
/// ```
/// # use liquid_rust::*;
/// # struct MyApp;
/// # struct MyWidget;
/// # struct MyControl<S: 'static> { action: Action<S> }
/// # struct MyPanel;
/// # impl<S: 'static> Widget<S> for MyWidget { type State = (); }
/// # impl<S: 'static> Widget<S> for MyControl<S> { type State = (); }
/// # impl Widget<MyApp> for MyPanel { type State = (); }
/// impl_view!(MyWidget);          // for a widget without callbacks
/// impl_view!(MyControl<S>);      // for a widget with callbacks into the app
/// impl_view!(MyPanel for MyApp); // for a widget that only works with one app
/// ```
#[macro_export]
macro_rules! impl_view {
    ($t:ident < S >) => {
        impl<S: 'static> $crate::View<S> for $t<S> {
            fn el(self) -> $crate::El<S> {
                $crate::El::new(self)
            }
        }
        impl<S: 'static> $crate::Children<S> for $t<S> {
            fn into_children(self) -> Vec<$crate::El<S>> {
                vec![$crate::El::new(self)]
            }
        }
    };
    ($t:ident for $s:ty) => {
        impl $crate::View<$s> for $t {
            fn el(self) -> $crate::El<$s> {
                $crate::El::new(self)
            }
        }
        impl $crate::Children<$s> for $t {
            fn into_children(self) -> Vec<$crate::El<$s>> {
                vec![$crate::El::new(self)]
            }
        }
    };
    ($t:ident) => {
        impl<S: 'static> $crate::View<S> for $t {
            fn el(self) -> $crate::El<S> {
                $crate::El::new(self)
            }
        }
        impl<S: 'static> $crate::Children<S> for $t {
            fn into_children(self) -> Vec<$crate::El<S>> {
                vec![$crate::El::new(self)]
            }
        }
    };
}

/// A list of views: a tuple of up to sixteen, a `Vec`, an array, what `map` and
/// `filter_map` of an iterator return, or a single component.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a list of views",
    label = "expected several views",
    note = "what only implements `View` becomes a list with a comma: `(child,)`",
    note = "more than sixteen children go into nested tuples or a `Vec`: `vec![a.el(), b.el()]`"
)]
pub trait Children<S: 'static> {
    /// The elements for the views, in their order.
    fn into_children(self) -> Vec<El<S>>;
}
impl<S: 'static, V: View<S>> Children<S> for Vec<V> {
    fn into_children(self) -> Vec<El<S>> {
        self.into_iter().map(View::el).collect()
    }
}
impl<S: 'static, V: View<S>, const N: usize> Children<S> for [V; N] {
    fn into_children(self) -> Vec<El<S>> {
        self.into_iter().map(View::el).collect()
    }
}
impl<S: 'static, V: View<S>, I: Iterator, F: FnMut(I::Item) -> V> Children<S> for std::iter::Map<I, F> {
    fn into_children(self) -> Vec<El<S>> {
        self.map(View::el).collect()
    }
}
impl<S: 'static, V: View<S>, I: Iterator, F: FnMut(I::Item) -> Option<V>> Children<S> for std::iter::FilterMap<I, F> {
    fn into_children(self) -> Vec<El<S>> {
        self.map(View::el).collect()
    }
}
/// Lets a component be the only child without a tuple around it. What uses [`impl_view!`]
/// can already.
macro_rules! only_child {
    ($([$($bounds:tt)*] $t:ty,)+) => {
        $(impl<S: 'static, $($bounds)*> Children<S> for $t {
            fn into_children(self) -> Vec<El<S>> {
                vec![self.el()]
            }
        })+
    };
}
only_child! {
    [] El<S>, [] &str, [] String, [] &String, [V: View<S>] Option<V>,
    [] AvatarStack, [] Button<S>, [] Card<S>, [] Chip<S>, [] ColorPanel<S>, [] ColorWell<S>, [] Disclosure<S>, [] Divider,
    [] DurationWheel<S>, [] EmptyState<S>, [] Label, [] LazyList<S>, [] ListDetail<S>, [] ListRow<S>, [] PageView<S>,
    [] Scroll<S>, [] Section<S>, [] SplitView<S>, [] Stack<S>, [] Table<S>, [] Text, [] TextEditor<S>, [] TextField<S>, [] TimeWheel<S>,
    [] Toolbar<S>, [] WheelGroup<S>, [] WheelPicker<S>, [] WindowFrame<S>,
    [T: NumericValue] Slider<S, T>, [T: NumericValue] RangeSlider<S, T>, [T: NumericValue] Stepper<S, T>,
    [T: Clone + PartialEq + 'static] Picker<S, T>, [T: Clone + PartialEq + 'static] RadioGroup<S, T>,
    [T: Clone + PartialEq + 'static] Segmented<S, T>, [T: Clone + PartialEq + 'static] Sidebar<S, T>,
    [T: Clone + PartialEq + 'static] TabBar<S, T>, [T: Clone + PartialEq + 'static] TabView<S, T>,
    [T: Clone + Eq + Hash + 'static] Outline<S, T>, [P: Clone + 'static] NavigationStack<S, P>,
    [V: DateValue] Calendar<S, V>, [V: PickerValue<Date>] DatePicker<S, V>, [V: PickerValue<Time>] TimePicker<S, V>,
}
macro_rules! tuples {
    ($($n:ident)+) => {
        impl<S: 'static, $($n: View<S>),+> Children<S> for ($($n,)+) {
            #[allow(non_snake_case)]
            fn into_children(self) -> Vec<El<S>> {
                let ($($n,)+) = self;
                vec![$($n.el()),+]
            }
        }
    };
}
tuples!(A);
tuples!(A B);
tuples!(A B C);
tuples!(A B C D);
tuples!(A B C D E);
tuples!(A B C D E F);
tuples!(A B C D E F G);
tuples!(A B C D E F G H);
tuples!(A B C D E F G H I);
tuples!(A B C D E F G H I J);
tuples!(A B C D E F G H I J K);
tuples!(A B C D E F G H I J K L);
tuples!(A B C D E F G H I J K L M);
tuples!(A B C D E F G H I J K L M N);
tuples!(A B C D E F G H I J K L M N O);
tuples!(A B C D E F G H I J K L M N O P);

/// A value together with the way to change it. Create one with [`bind!`](crate::bind), or
/// with [`Binding::new`] where the value is not simply a field:
///
/// ```
/// # use liquid_rust::*;
/// struct App { celsius: f32 }
///
/// fn view(app: &App, _: &ViewCx) -> El<App> {
///     let fahrenheit = Binding::new(app.celsius * 1.8 + 32.0, |app: &mut App, f, _| app.celsius = (f - 32.0) / 1.8);
///     column((
///         slider(0.0..=100.0, bind!(app.celsius)).label("Celsius"),
///         slider(32.0..=212.0, fahrenheit).label("Fahrenheit"),
///     ))
///     .el()
/// }
/// ```
#[must_use]
pub struct Binding<S: 'static, T> {
    /// What the control shows.
    pub value: T,
    /// What the user's changes do. `None` if nothing can be changed.
    pub set: Option<OnChange<S, T>>,
}
impl<S: 'static, T: Clone> Clone for Binding<S, T> {
    fn clone(&self) -> Self {
        Binding { value: self.value.clone(), set: self.set.clone() }
    }
}
impl<S: 'static, T: fmt::Debug> fmt::Debug for Binding<S, T> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Binding").field("value", &self.value).finish_non_exhaustive()
    }
}
impl<S: 'static, T> Binding<S, T> {
    /// A value, and what to do with a new one.
    pub fn new(value: T, set: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        Binding { value, set: Some(Rc::new(set)) }
    }
    /// Like [`Binding::new`]. The unused reference tells the compiler what `S` is.
    #[doc(hidden)]
    pub fn of(_: &S, value: T, set: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self {
        Self::new(value, set)
    }
}
impl<S: 'static, T: 'static> Binding<S, T> {
    /// Also runs `f` after the value has been set.
    pub fn and_then(mut self, f: impl Fn(&mut S, &mut Cx) + 'static) -> Self {
        let set = self.set.take();
        self.set = Some(Rc::new(move |s, v, cx| {
            if let Some(set) = &set {
                set(s, v, cx);
            }
            f(s, cx);
        }));
        self
    }
}
impl<S: 'static, T> From<T> for Binding<S, T> {
    /// A fixed value. Controls that are given one cannot be changed by the user
    /// unless they are also given an `on_change` callback.
    fn from(value: T) -> Self {
        Binding { value, set: None }
    }
}

/// Connects a control to a field of the app's state, given a reference to it.
///
/// `bind!(app.draft?.title)` reaches into an `Option`. While that is `None`, the control
/// shows the default value and changes nothing.
///
/// ```
/// # use liquid_rust::*;
/// # struct App { settings: Settings }
/// # struct Settings { dark_mode: bool }
/// # fn view(app: &App) -> impl View<App> {
/// toggle("Dark mode", bind!(app.settings.dark_mode))
/// # }
/// ```
///
/// is short for
///
/// ```
/// # use liquid_rust::*;
/// # struct App { settings: Settings }
/// # struct Settings { dark_mode: bool }
/// # fn view(app: &App) -> impl View<App> {
/// toggle("Dark mode", app.settings.dark_mode).on_change(|app: &mut App, v, _| app.settings.dark_mode = v)
/// # }
/// ```
#[macro_export]
macro_rules! bind {
    ($s:ident . $($f:tt).+) => {
        $crate::Binding::of(&*$s, $s.$($f).+.clone(), |__s, __v, _| __s.$($f).+ = __v)
    };
    ($s:ident . $f:ident ? . $($g:tt).+) => {
        $crate::Binding::of(
            &*$s,
            $s.$f.as_ref().map(|__f| __f.$($g).+.clone()).unwrap_or_default(),
            |__s, __v, _| {
                if let Some(__f) = &mut __s.$f {
                    __f.$($g).+ = __v
                }
            },
        )
    };
}

/// Turns a closure into an [`Action`], for widgets that store callbacks.
pub fn action<S: 'static>(f: impl Fn(&mut S, &mut Cx) + 'static) -> Action<S> {
    Rc::new(f)
}
