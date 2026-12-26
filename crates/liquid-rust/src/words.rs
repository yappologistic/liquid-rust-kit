//! The words that components bring themselves, and their translation.

use std::cell::RefCell;

/// Every word that components show, or say to a screen reader, by themselves. Everything
/// else comes from the app. For dates, see [`DateLocale`](crate::DateLocale).
pub const BUILT_IN_WORDS: &[&str] = &[
    "Back",
    "Beige",
    "Black",
    "Blue",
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
    "Cut",
    "Cyan",
    "Dark blue",
    "Dark brown",
    "Dark green",
    "Dark grey",
    "Dark red",
    "Dismiss",
    "Expand",
    "Expanded",
    "Green",
    "Grey",
    "Hex code",
    "Hide",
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
    "Paste",
    "Pink",
    "Purple",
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
    "Show",
    "Sidebar",
    "Sorted in ascending order",
    "Sorted in descending order",
    "Suggestions",
    "Swatches",
    "Teal",
    "Total",
    "Undo",
    "White",
    "Yellow",
    "maximum",
    "minimum",
    "{first} to {last}",
    "{score} of {most} stars",
];

type Translate = Box<dyn Fn(&str) -> Option<String>>;
thread_local! {
    static TRANSLATE: RefCell<Option<Translate>> = const { RefCell::new(None) };
}

/// Translates the [words that components bring themselves](BUILT_IN_WORDS). `f` gets the
/// English word and returns `None` to keep it. Call this before the app runs, on the same
/// thread, or whenever the user changes the language.
///
/// ```
/// use liquid_rust::translate;
///
/// translate(|word| {
///     let danish = match word {
///         "Back" => "Tilbage",
///         "Copy" => "Kopiér",
///         _ => return None,
///     };
///     Some(danish.into())
/// });
/// ```
pub fn translate(f: impl Fn(&str) -> Option<String> + 'static) {
    TRANSLATE.set(Some(Box::new(f)));
}

/// The word in the language of the app.
pub(crate) fn tr(word: &str) -> String {
    debug_assert!(BUILT_IN_WORDS.contains(&word), "{word:?} is missing from the list of built-in words");
    TRANSLATE.with_borrow(|t| t.as_ref().and_then(|f| f(word))).unwrap_or_else(|| word.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_can_be_translated_one_by_one() {
        translate(|w| (w == "Back").then(|| "Zurück".into()));
        assert_eq!((tr("Back").as_str(), tr("Copy").as_str()), ("Zurück", "Copy"));
        TRANSLATE.set(None);
        assert!(BUILT_IN_WORDS.is_sorted());
    }
}
