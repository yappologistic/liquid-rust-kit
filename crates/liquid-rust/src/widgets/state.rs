//! State that belongs to a part of the interface instead of the app.

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::Rc;

use crate::{BuildCx, El, View, Widget};

thread_local! {
    /// How often any [`Local`] state may have changed.
    pub(crate) static CHANGES: Cell<u64> = const { Cell::new(0) };
}

/// A handle to local state. Clone it into callbacks; every callback rebuilds the
/// interface, so changes show up right away.
#[derive(Debug)]
pub struct Local<T>(Rc<RefCell<T>>);
impl<T> Clone for Local<T> {
    fn clone(&self) -> Self {
        Local(self.0.clone())
    }
}
impl<T> Local<T> {
    /// A handle to a new value. [`with_state`] creates one by itself.
    pub fn new(v: T) -> Self {
        Local(Rc::new(RefCell::new(v)))
    }
    /// Reads the value. Panics while [`borrow_mut`](Self::borrow_mut) is in use.
    pub fn borrow(&self) -> Ref<'_, T> {
        self.0.borrow()
    }
    /// Changes the value in place. Panics while another borrow is in use, so do not keep it.
    pub fn borrow_mut(&self) -> RefMut<'_, T> {
        CHANGES.set(CHANGES.get() + 1);
        self.0.borrow_mut()
    }
    /// Replaces the value.
    pub fn set(&self, v: T) {
        *self.borrow_mut() = v;
    }
}
impl<T: Clone> Local<T> {
    /// A copy of the value.
    pub fn get(&self) -> T {
        self.0.borrow().clone()
    }
}
impl<T: Clone + 'static> Local<T> {
    /// Connects a control to the local value.
    pub fn bind<S: 'static>(&self) -> crate::Binding<S, T> {
        let me = self.clone();
        crate::Binding::new(self.get(), move |_, v, _| me.set(v))
    }
}

type Build<S, T> = Box<dyn FnOnce(&Local<T>) -> El<S>>;

/// Builds a view with state of its own, which lasts for as long as the view exists.
///
/// ```
/// # use liquid_rust::*;
/// # struct App;
/// # fn view(app: &App) -> impl View<App> {
/// with_state(|| 0, |count| button(format!("Pressed {} times", count.get())).on_press({
///     let count = count.clone();
///     move |_, _| *count.borrow_mut() += 1
/// }))
/// # }
/// ```
pub fn with_state<S: 'static, T: 'static, V: View<S>>(
    init: impl FnOnce() -> T + 'static,
    build: impl FnOnce(&Local<T>) -> V + 'static,
) -> El<S> {
    El::new(WithState { init: Some(Box::new(init)), build: Some(Box::new(move |l: &Local<T>| build(l).el())) })
}
struct WithState<S: 'static, T> {
    init: Option<Box<dyn FnOnce() -> T>>,
    build: Option<Build<S, T>>,
}
#[doc(hidden)]
pub struct Slot<T>(Option<Local<T>>);
impl<T> Default for Slot<T> {
    fn default() -> Self {
        Slot(None)
    }
}
impl<S: 'static, T: 'static> Widget<S> for WithState<S, T> {
    type State = Slot<T>;
    fn build(&mut self, st: &mut Slot<T>, cx: &mut BuildCx<S>) {
        if st.0.is_none() {
            st.0 = self.init.take().map(|f| Local::new(f()));
        }
        if let (Some(l), Some(b)) = (&st.0, self.build.take()) {
            cx.children.push(b(l));
        }
    }
}
