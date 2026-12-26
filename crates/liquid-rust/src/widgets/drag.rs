//! Views that can be dragged to others.

use std::any::{Any, type_name};
use std::rc::Rc;

use crate::view::wrap;
use crate::{Animated, Corners, Cx, El, Env, OnChange, PaintCx, Rect, Spring, Widget};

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
type Take<S> = Box<dyn Fn(&mut S, &dyn Any, &mut Cx)>;
pub(crate) struct Target<S: 'static> {
    pub accepts: Accepts<S>,
    pub take: Take<S>,
    pub type_name: &'static str,
}
impl<S: 'static> Target<S> {
    pub fn new<T: Clone + 'static>(accepts: impl Fn(&S, &T) -> bool + 'static, take: OnChange<S, T>) -> Self {
        Target {
            type_name: type_name::<T>(),
            accepts: Box::new(move |s, v| v.downcast_ref().is_some_and(|v| accepts(s, v))),
            take: Box::new(move |s, v, cx| {
                if let Some(v) = v.downcast_ref::<T>() {
                    take(s, v.clone(), cx);
                }
            }),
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
/// Shows that something would land in `r`.
pub(crate) fn light<S: 'static>(cx: &mut PaintCx<S>, r: Rect, shape: Corners, t: f32) {
    let c = cx.env().tint;
    cx.scene.fill(r, shape, c.alpha(0.1 * t));
    cx.scene.stroke(r, shape, 2.0, cx.env().ring().fade(t));
}
