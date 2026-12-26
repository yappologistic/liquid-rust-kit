//! Views that can be dragged to others.

use std::any::{Any, type_name};
use std::rc::Rc;

use crate::view::wrap;
use crate::{Animated, Corners, Cx, El, Env, Id, OnChange, PaintCx, Rect, Spring, Widget, rect};

/// What a view does when things are dragged about in the window.
pub(crate) enum Part<S: 'static> {
    Source(PickUp<S>),
    Target(Rc<Target<S>>),
}
/// What the pointer carries.
pub(crate) struct Load<S: 'static> {
    pub value: Rc<dyn Any>,
    /// `None` for a picture of the view itself.
    pub preview: Option<El<S>>,
    pub type_name: &'static str,
}
type PickUp<S> = Rc<dyn Fn(&S) -> Load<S>>;
type Accepts<S> = Box<dyn Fn(&S, &dyn Any) -> bool>;
/// The number is the place among the children, for targets that take things between them.
type Take<S> = Box<dyn Fn(&mut S, &dyn Any, usize, &mut Cx)>;
pub(crate) struct Target<S: 'static> {
    pub accepts: Accepts<S>,
    pub take: Take<S>,
    /// It takes things between the children of the column in it.
    pub between: bool,
    pub type_name: &'static str,
}
impl<S: 'static> Target<S> {
    pub fn new<T: Clone + 'static>(accepts: impl Fn(&S, &T) -> bool + 'static, take: OnChange<S, T>) -> Self {
        Target {
            type_name: type_name::<T>(),
            accepts: Box::new(move |s, v| v.downcast_ref().is_some_and(|v| accepts(s, v))),
            take: Box::new(move |s, v, _, cx| {
                if let Some(v) = v.downcast_ref::<T>() {
                    take(s, v.clone(), cx);
                }
            }),
            between: false,
        }
    }
    pub fn between<T: Clone + 'static>(f: impl Fn(&mut S, T, usize, &mut Cx) + 'static) -> Self {
        Target {
            type_name: type_name::<T>(),
            accepts: Box::new(|_, v| v.is::<T>()),
            take: Box::new(move |s, v, i, cx| {
                if let Some(v) = v.downcast_ref::<T>() {
                    f(s, v.clone(), i, cx);
                }
            }),
            between: true,
        }
    }
}

pub(crate) fn source<S: 'static, T: 'static>(
    value: impl Fn(&S) -> T + 'static,
    preview: impl Fn(&S, &T) -> Option<El<S>> + 'static,
) -> Part<S> {
    Part::Source(Rc::new(move |app| {
        let value = value(app);
        let preview = preview(app, &value);
        Load { value: Rc::new(value), preview, type_name: type_name::<T>() }
    }))
}

/// The shape of a view that says nothing about it.
pub(crate) fn shape(env: &Env, own: Option<Corners>, r: Rect) -> Corners {
    own.unwrap_or_else(|| if env.row { 8.0 } else { 12.0f32.min(r.h / 2.0) }.into())
}

/// Around a view that can be dragged. It fades while it is on its way.
pub(crate) struct Draggable;
impl<S: 'static> Widget<S> for Draggable {
    type State = Animated<f32>;
    fn paint(&mut self, away: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        let gone = cx.core.dragged == Some(cx.id());
        let t = cx.fade(away, gone as u8 as f32, Spring::QUICK);
        cx.scene.push_opacity(1.0 - 0.65 * t);
        cx.paint_children();
        cx.scene.pop_opacity();
    }
    fn hit_test(&self) -> bool {
        true
    }
}

/// Around a view that takes what is dropped on it. It lights up when that would happen.
pub(crate) struct DropZone;
impl<S: 'static> Widget<S> for DropZone {
    type State = Animated<f32>;
    fn paint(&mut self, lit: &mut Animated<f32>, cx: &mut PaintCx<S>) {
        cx.paint_children();
        let over = cx.core.drop_target == Some(cx.id());
        let t = cx.fade(lit, over as u8 as f32, Spring::QUICK);
        if t > 0.0 {
            let r = cx.bounds();
            let shape = shape(cx.env(), cx.children[0].shape, r);
            light(cx, r, shape, t);
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}
pub(crate) fn drop_zone<S: 'static>(v: El<S>, t: Target<S>) -> El<S> {
    El { part: Some(Part::Target(Rc::new(t))), ..wrap(v, DropZone) }
}

/// Where something would go in a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// How many children come before it, without the one on its way.
    pub index: usize,
    /// Where to draw a line, unless it would stay where it is.
    pub line: Option<f32>,
}
/// Finds the place for what has been picked up from `source`, with the pointer at height `y`.
pub(crate) fn place_at<S: 'static>(mut column: &El<S>, source: Id, y: f32) -> Place {
    while let ([inner], true) = (&column.children[..], column.wraps) {
        column = inner;
    }
    let all: Vec<&El<S>> = column.children.iter().filter(|c| !c.absent).collect();
    let own = all.iter().position(|c| c.find(source).is_some());
    let rects = |(i, c): (usize, &&El<S>)| (Some(i) != own).then(|| (i, c.node.window_rect()));
    let others: Vec<(usize, Rect)> = all.iter().enumerate().filter_map(rects).collect();
    let index = others.iter().filter(|(_, r)| r.center().y < y).count();
    let before = index.checked_sub(1).map(|i| others[i]);
    let after = others.get(index).copied();
    let near = |other: Option<(usize, Rect)>| other.zip(own).is_some_and(|(o, own)| o.0.abs_diff(own) == 1);
    let line = match (before, after) {
        _ if near(before) || near(after) => None,
        (Some(a), Some(b)) => Some((a.1.bottom() + b.1.y) / 2.0),
        (Some(a), None) => Some(a.1.bottom() + 4.0),
        (None, Some(b)) => Some(b.1.y - 4.0),
        (None, None) => None,
    };
    Place { index, line }
}

/// Around a column that takes what is dropped between its children.
pub(crate) struct DropColumn;
#[derive(Default)]
pub(crate) struct DropLine {
    shown: Animated<f32>,
    y: Animated<f32>,
}
impl<S: 'static> Widget<S> for DropColumn {
    type State = DropLine;
    fn paint(&mut self, st: &mut DropLine, cx: &mut PaintCx<S>) {
        cx.paint_children();
        let r = cx.bounds();
        let here = cx.core.drop_target == Some(cx.id());
        let line = cx.core.drop_place.filter(|_| here).and_then(|p| p.line);
        if let Some(y) = line {
            // It appears in its place, and glides on from there.
            if st.shown.value() < 0.05 {
                st.y.snap(y - r.y);
            }
            cx.animate(&mut st.y, y - r.y, Spring::SNAPPY);
        }
        let t = cx.fade(&mut st.shown, line.is_some() as u8 as f32, Spring::QUICK);
        if t > 0.0 {
            let (y, ink) = (cx.to_pixels(r.y + st.y.value()), cx.env().tint_ink().fade(t));
            cx.scene.fill(rect(r.x, y - 1.5, r.w, 3.0), 1.5, ink);
        }
    }
    fn hit_test(&self) -> bool {
        true
    }
}
/// Shows that something would land in `r`.
pub(crate) fn light<S: 'static>(cx: &mut PaintCx<S>, r: Rect, shape: Corners, t: f32) {
    let c = cx.env().tint;
    cx.scene.fill(r, shape, c.alpha(0.1 * t));
    cx.scene.stroke(r, shape, 2.0, cx.env().ring().fade(t));
}
