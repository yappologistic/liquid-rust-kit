//! The words that components bring themselves, and their translation.

use std::cell::RefCell;

use crate::Locale;

/// Every word that components show, or say to a screen reader, by themselves. Everything
/// else comes from the app. For dates, see [`DateLocale`](crate::DateLocale).
///
/// They are translated into the languages that the app names in
/// [`App::languages`](crate::App::languages), as far as the toolkit knows them.
pub const BUILT_IN_WORDS: &[&str] = &[
    "About {name}",
    "Back",
    "Backspace",
    "Beige",
    "Black",
    "Blue",
    "Bring All to Front",
    "Brown",
    "Choose…",
    "Clear",
    "Close",
    "Close inspector",
    "Close sidebar",
    "Collapse",
    "Collapsed",
    "Commands",
    "Context menu",
    "Copy",
    "Ctrl",
    "Cut",
    "Cyan",
    "Dark blue",
    "Dark brown",
    "Dark green",
    "Dark grey",
    "Dark red",
    "Del",
    "Dismiss",
    "Edit",
    "End",
    "Enter",
    "Esc",
    "Expand",
    "Expanded",
    "File",
    "Green",
    "Grey",
    "Help",
    "Hex code",
    "Hide",
    "Hide Others",
    "Hide {name}",
    "Home",
    "Hours",
    "Hue",
    "Indigo",
    "Lavender",
    "Light blue",
    "Light green",
    "Light grey",
    "Light pink",
    "Light yellow",
    "Loading",
    "Maximize",
    "Menu",
    "Menu bar",
    "Minimize",
    "Mint",
    "Minutes",
    "More",
    "No date",
    "No results",
    "No time",
    "OK",
    "Olive",
    "Opacity",
    "Orange",
    "Page",
    "Page Down",
    "Page Up",
    "Paste",
    "Pink",
    "Purple",
    "Quit {name}",
    "Rating",
    "Recent",
    "Red",
    "Redo",
    "Resize inspector",
    "Resize sidebar",
    "Restore",
    "Saturation and brightness",
    "Search",
    "Search commands",
    "Seconds",
    "Select all",
    "Services",
    "Shift",
    "Show",
    "Show All",
    "Sidebar",
    "Sorted in ascending order",
    "Sorted in descending order",
    "Space",
    "Suggestions",
    "Swatches",
    "Teal",
    "Total",
    "Undo",
    "White",
    "Window",
    "Yellow",
    "Zoom",
    "h",
    "maximum",
    "min",
    "minimum",
    "s",
    "{first} to {last}",
    "{score} of {most} stars",
];

type Translate = Box<dyn Fn(&str) -> Option<String>>;
thread_local! {
    static TRANSLATE: RefCell<Option<Translate>> = const { RefCell::new(None) };
}

/// Replaces single [words that components bring themselves](BUILT_IN_WORDS), or translates them
/// into a language that is not among those that come with the toolkit. `f` gets the English
/// word and returns `None` to leave it as it is. Call this before the app runs, on the same
/// thread.
///
/// ```
/// use liquid_rust::{Locale, translate};
///
/// translate(|word| {
///     let catalan = match word {
///         _ if Locale::shared().language() != "ca" => return None,
///         "Back" => "Enrere",
///         "Copy" => "Copia",
///         _ => return None,
///     };
///     Some(catalan.into())
/// });
/// ```
pub fn translate(f: impl Fn(&str) -> Option<String> + 'static) {
    TRANSLATE.set(Some(Box::new(f)));
}

/// The word in the language of the app.
pub(crate) fn tr(word: &str) -> String {
    debug_assert!(BUILT_IN_WORDS.contains(&word), "{word:?} is missing from the list of built-in words");
    let own = TRANSLATE.with_borrow(|t| t.as_ref().and_then(|f| f(word)));
    own.unwrap_or_else(|| Locale::shared().word(word).unwrap_or(word).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_can_be_translated_one_by_one() {
        translate(|w| (w == "Back").then(|| "Zurück".into()));
        assert_eq!((tr("Back").as_str(), tr("Copy").as_str()), ("Zurück", "Copy"));
        Locale::share(&Locale::new("fr").into());
        assert_eq!((tr("Back").as_str(), tr("Copy").as_str()), ("Zurück", "Copier"));
        TRANSLATE.set(None);
        assert!(BUILT_IN_WORDS.is_sorted());
    }
}
