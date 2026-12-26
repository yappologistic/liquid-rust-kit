//! Parts of the interface that are only made again when what they show has changed.

use std::hash::Hash;
use std::rc::Rc;

use crate::core::Circumstances;
use crate::el::{Constraints, Keep, same_env};
use crate::overlay::key_of;
use crate::{BuildCx, El, Env, LayoutCx, Size, View, Widget};

/// Shows what `view` returns, and does not call it again until `of` changes. Laying it out
/// again is not necessary either. That helps where much is shown that seldom changes, next to
/// something that often does, such as a text field.
///
/// ```
/// # use liquid_rust::*;
/// struct App { search: String, orders: Vec<(String, u32)> }
///
/// fn view(app: &App) -> impl View<App> {
///     let orders = memo(&app.orders, |app: &App| {
///         let row = |(name, count): &(String, u32)| row((text(name), spacer(), text(count.to_string())));
///         column(app.orders.iter().map(row).collect::<Vec<_>>())
///     });
///     column((search_field(bind!(app.search)), scroll(orders)))
/// }
/// ```
///
/// `of` has to say everything about the app that the view depends on, including what its
/// callbacks capture, or else it goes on showing what was there before. Comparing takes a hash
/// of all of it. For a lot of data, count its changes in the app and pass that number.
///
/// What the view depends on otherwise is taken care of: the theme and everything else that is
/// inherited, the size of the window, [`Local`](crate::Local) state, and what elements inside
/// ask for. After anything that the user does with one of them, the view is called again.
///
/// For rows of the same kind, [`lazy_list`](crate::lazy_list) does less work still, since it
/// only makes those that can be seen.
pub fn memo<S: 'static, V: View<S>>(of: impl Hash, view: impl Fn(&S) -> V + 'static) -> El<S> {
    let mut e = El::new(Memo { of: key_of(of), view: Box::new(move |app| view(app).el()) });
    e.keep = Keep::Whole;
    e
}
type Make<S> = Box<dyn Fn(&S) -> El<S>>;
struct Memo<S: 'static> {
    of: u64,
    view: Make<S>,
}

#[derive(Default)]
struct MemoState {
    /// What it was made of, and what it would look different in.
    made: Option<(u64, Rc<Env>, Circumstances)>,
    /// The space it was given last, and what became of it, if the same would do again.
    laid: Option<(Constraints, Size, Option<f32>, Option<f32>)>,
}
impl<S: 'static> Widget<S> for Memo<S> {
    type State = MemoState;
    fn build(&mut self, st: &mut MemoState, cx: &mut BuildCx<S>) {
        let same = st.made.as_ref().is_some_and(|(of, env, circumstances)| {
            *of == self.of && same_env(env, cx.env()) && *circumstances == cx.core.circumstances()
        });
        if !cx.keep_previous(same) {
            *st = MemoState::default();
        }
    }
    fn layout(&mut self, st: &mut MemoState, cx: &mut LayoutCx<S>, c: Constraints) -> Size {
        if st.made.is_none() {
            let view = (self.view)(cx.app);
            cx.set_children(vec![view]);
            st.made = Some((self.of, cx.env().clone(), cx.core.circumstances()));
        }
        if let Some((_, size, baseline, inset)) = st.laid.filter(|l| l.0 == c && !cx.is_stirred()) {
            cx.set_baseline(baseline);
            cx.set_text_inset(inset);
            return size;
        }
        let (size, lasts) = cx.layout_apart(|cx| cx.layout_stacked(c));
        // Around it, text that can be selected is registered whenever it is laid out.
        let lasts = lasts && cx.env().area.is_none();
        st.laid = lasts.then_some((c, size, cx.node.baseline, cx.node.text_inset));
        size
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::*;

    #[derive(Default)]
    struct App {
        other: String,
        rows: Vec<bool>,
        saved: usize,
        opened: Option<usize>,
        calls: Rc<Cell<usize>>,
        without: bool,
    }
    fn rows(app: &App) -> El<App> {
        app.calls.set(app.calls.get() + 1);
        let row = |(i, on): (usize, &bool)| {
            let more = with_state(
                || false,
                move |open| {
                    let button = button(format!("More {i}")).on_press({
                        let open = open.clone();
                        move |_, _| open.set(!open.get())
                    });
                    column((button, open.get().then(|| text(format!("Details {i}")))))
                },
            );
            let options = menu_button(
                format!("Options {i}"),
                menu([menu_item("Open").on_select(move |a: &mut App, _| a.opened = Some(i))]),
            );
            row((checkbox(format!("Row {i}"), *on).on_change(move |a: &mut App, v, _| a.rows[i] = v), more, options))
        };
        column(app.rows.iter().enumerate().map(row).collect::<Vec<_>>())
            .shortcut("cmd+s", |a: &mut App, _| a.saved += 1)
    }
    fn view(app: &App, _: &ViewCx) -> El<App> {
        let list = if app.without { rows(app) } else { memo(&app.rows, rows) };
        column((text_field(bind!(app.other)).label("Other"), scroll(list).flex(1.0))).padding(10.0).el()
    }
    fn harness(without: bool) -> Harness<App> {
        let app = App { rows: vec![false; 60], without, ..Default::default() };
        let mut h = Harness::with_size(app, 500.0, 400.0, view);
        h.settle();
        h
    }
    /// How often the view was called while `f` ran.
    fn calls(h: &mut Harness<App>, f: impl FnOnce(&mut Harness<App>)) -> usize {
        let before = h.state.calls.get();
        f(h);
        h.settle();
        h.state.calls.get() - before
    }

    #[test]
    fn what_stays_the_same_is_not_made_again() {
        let mut h = harness(false);
        h.click_label("Other");
        h.settle();
        h.work();
        assert_eq!(calls(&mut h, |h| h.type_text("a")), 0);
        let work = h.work();
        assert!(work.built < 20 && work.laid_out < 40, "{work:?}");
        // What is inside still works, and changes when the app does.
        assert_eq!(calls(&mut h, |h| h.click_label("Row 1")), 1);
        assert!(h.state.rows[1]);
        assert_eq!(calls(&mut h, |h| h.update(|a| a.rows[2] = true)), 1);
        assert_eq!(calls(&mut h, |h| h.update(|a| a.other.clear())), 0);
        // And so do its own state, shortcuts and overlays.
        h.click_label("More 1");
        h.settle();
        assert!(h.exists("Details 1"));
        h.update(|a| a.other.push('x'));
        h.settle();
        assert!(h.exists("Details 1"));
        h.shortcut("cmd+s");
        assert_eq!(h.state.saved, 1);
        h.click_label("Options 1");
        h.settle();
        h.update(|a| a.other.push('x'));
        h.settle();
        h.click_label("Open");
        assert_eq!(h.state.opened, Some(1));
    }

    #[test]
    fn everything_it_inherits_makes_it_new() {
        let mut h = harness(false);
        assert!(calls(&mut h, |h| h.set_appearance(Appearance::Dark)) > 0);
        assert!(
            calls(&mut h, |h| h.settings(Settings { accent: Some(Color::hex(0xff0000)), ..Default::default() })) > 0
        );
        let rtl = Settings { direction: Some(LayoutDirection::RightToLeft), ..Default::default() };
        assert!(calls(&mut h, |h| h.settings(rtl)) > 0);
        assert!(calls(&mut h, |h| h.resize(420.0, 400.0)) > 0);
    }

    #[test]
    fn text_in_it_can_still_be_selected_after_a_rebuild() {
        let copied = |with: bool| {
            let page = |_: &u32| column((text("One"), text("Two")));
            let view = move |n: &u32, _: &ViewCx| {
                selection_area(if with { memo(0, page) } else { page(n).el() }).padding(20.0)
            };
            let mut h = Harness::with_size(0, 300.0, 200.0, view);
            h.settle();
            h.update(|n| *n += 1);
            h.settle();
            let (from, to) = (h.get("One").rect, h.get("Two").rect);
            h.drag(from.origin() + pt(0.0, 5.0), pt(to.right() + 20.0, to.center().y));
            h.shortcut("cmd+c");
            h.clipboard().unwrap_or_default()
        };
        assert!(copied(true).starts_with("One") && copied(true).ends_with("Two"));
        assert_eq!(copied(true), copied(false));
    }

    #[test]
    fn nobody_can_tell_that_it_is_there() {
        let mut state = 5u32;
        let mut rng = |n: u32| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) % n
        };
        let mut all = [harness(false), harness(true)];
        for step in 0..500 {
            let (p, what, i) = (pt(rng(500) as f32, rng(400) as f32), rng(12), rng(60) as usize);
            for h in &mut all {
                match what {
                    0..=2 => h.click(p),
                    3 => h.move_to(p),
                    4 => h.wheel(p, rng_from(p, 400.0)),
                    5 => h.key(NamedKey::Tab),
                    6 => h.key(NamedKey::Space),
                    7 => h.type_text("a"),
                    8 => h.update(|a| {
                        let i = i % a.rows.len();
                        a.rows[i] ^= true;
                    }),
                    9 => h.update(|a| a.rows.truncate(a.rows.len().max(31) - 1)),
                    10 => h.shortcut("cmd+s"),
                    _ => h.resize(400.0 + p.x / 5.0, 400.0),
                }
                h.run(0.1);
            }
            let [a, b] = &all;
            let (one, other) = (a.drawn(), b.drawn());
            let apart = one.iter().zip(&other).find(|(a, b)| Drawn { id: b.id, ..(*a).clone() } != **b);
            assert!(one.len() == other.len() && apart.is_none(), "step {step}, {what} at {p:?}: {apart:?}");
            let app = |h: &Harness<App>| (h.state.rows.clone(), h.state.other.clone(), h.state.saved, h.state.opened);
            assert_eq!(app(a), app(b), "step {step}: action {what} at {p:?}");
        }
        assert!(all[0].state.calls.get() < all[1].state.calls.get());
    }
    fn rng_from(p: Point, range: f32) -> f32 {
        (p.x * 7.0 + p.y * 3.0) % range - range / 2.0
    }
}
