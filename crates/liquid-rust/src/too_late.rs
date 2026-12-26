//! Says what is wrong when a method of a component is called on an [`El`].

use crate::{Cx, El};

/// What the methods below ask for and an [`El`] does not have. Without them, the compiler would
/// only say that there is no such method, although it is right there in the documentation.
///
/// ```compile_fail,E0277
/// # use liquid_rust::*;
/// # fn view() -> El<bool> {
/// button("Save").tooltip("Saves the file").on_press(|saved: &mut bool, _| *saved = true)
/// # }
/// ```
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "the methods of a component come before those of every view",
    label = "call this one earlier, before `.padding(..)`, `.width(..)`, `.tooltip(..)` and the like",
    note = "those turn a component into a plain `El`, which no longer has it"
)]
pub trait Component {}

macro_rules! too_late {
    ($($without:ident)*; $($with_one:ident)*; $($action:ident)*; $($change:ident)*) => {
        impl<S: 'static> El<S> {
            $(#[doc(hidden)]
            pub fn $without(self) -> Self where Self: Component {
                self
            })*
            $(#[doc(hidden)]
            pub fn $with_one<T>(self, _: T) -> Self where Self: Component {
                self
            })*
            $(#[doc(hidden)]
            pub fn $action(self, _: impl Fn(&mut S, &mut Cx) + 'static) -> Self where Self: Component {
                self
            })*
            $(#[doc(hidden)]
            pub fn $change<T>(self, _: impl Fn(&mut S, T, &mut Cx) + 'static) -> Self where Self: Component {
                self
            })*
        }
    };
}
too_late! {
    prominent bordered plain destructive large_title title title2 title3 headline callout subheadline footnote caption
    bold semibold italic secondary tertiary single_line hide_label separators vertical horizontal;
    gap items justify icon trailing_icon style radius color label placeholder max_lines text_align weight format step
    selection subtitle detail leading trailing pinned footer message;
    on_press on_submit;
    on_change on_commit on_activate
}
