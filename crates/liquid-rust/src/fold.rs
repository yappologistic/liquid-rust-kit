//! Makes texts alike that people take for the same while they look for something.

use icu_normalizer::properties::CanonicalComposition;

use crate::locale::digit;

/// What is left of `text` without case, accents and marks: `É` becomes `e`, `ß` becomes `ss`, and
/// a vowel mark in Arabic nothing. The letters of a language that has no such things stay.
pub(crate) fn fold(text: &str) -> String {
    letters(text).map(|(_, c)| c).collect()
}
/// The same, with where each letter begins in `text`.
pub(crate) fn letters(text: &str) -> impl Iterator<Item = (usize, char)> {
    // Names of files on macOS have accents, and the parts of Korean syllables, as characters of
    // their own. Together they can be another letter, such as `й`, and not only an accented one.
    let (compose, mut rest) = (CanonicalComposition::new(), text.char_indices().peekable());
    let whole = std::iter::from_fn(move || {
        let (at, mut c) = rest.next()?;
        while let Some(both) = rest.peek().and_then(|next| compose.compose(c, next.1)) {
            c = both;
            rest.next();
        }
        Some((at, c))
    });
    whole.flat_map(|(at, c)| c.to_lowercase().flat_map(plain).flatten().map(move |c| (at, c)))
}

/// `c` is in lower case.
fn plain(c: char) -> [Option<char>; 2] {
    if c.is_ascii() {
        return [Some(c), None];
    }
    if let Some(d) = digit(c) {
        return [char::from_digit(d, 10), None];
    }
    let shifted = |by: u32| char::from_u32(c as u32 - by).unwrap_or(c);
    let one = match c {
        'ß' => return [Some('s'); 2],
        'æ' => return [Some('a'), Some('e')],
        'œ' => return [Some('o'), Some('e')],
        // Accents on their own, the points of Hebrew, the vowels of Arabic and its long line,
        // a dot below letters in Hindi, and signs that only shape or direct text.
        '\u{300}'..='\u{36f}'
        | '\u{591}'..='\u{5bd}'
        | '\u{5bf}'
        | '\u{5c1}'..='\u{5c2}'
        | '\u{5c4}'..='\u{5c5}'
        | '\u{5c7}'
        | '\u{61c}'
        | '\u{640}'
        | '\u{64b}'..='\u{65f}'
        | '\u{670}'
        | '\u{93c}'
        | '\u{200b}'..='\u{200f}'
        | '\u{2066}'..='\u{2069}' => return [None; 2],
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ạ'..='ặ' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'ẹ'..='ệ' => 'e',
        'ğ' => 'g',
        'ì'..='ï' | 'ĩ' | 'ī' | 'į' | 'ı' | 'ỉ'..='ị' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' | 'ơ' | 'ọ'..='ợ' => 'o',
        'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ů' | 'ű' | 'ư' | 'ụ'..='ự' => 'u',
        'ý' | 'ÿ' | 'ỳ'..='ỹ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'ё' => 'е',
        'ґ' => 'г',
        'آ' | 'أ' | 'إ' | 'ٱ' => 'ا',
        'ة' => 'ه',
        // Persian has letters of its own for these two.
        'ى' | 'ی' => 'ي',
        'ک' => 'ك',
        // The wide letters of East Asian fonts, and katakana as hiragana.
        '！'..='～' => shifted(0xfee0).to_ascii_lowercase(),
        'ァ'..='ヶ' => shifted(0x60),
        c => c,
    };
    [Some(one), None]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_people_take_for_the_same_is_the_same() {
        for (a, b) in [
            ("Über ÉCRIRE Łódź", "uber ecrire lodz"),
            // The two letters i of Turkish, of which one turns into two characters.
            ("İstanbul", "istanbul"),
            ("ISPARTA", "ısparta"),
            ("Straße", "STRASSE"),
            ("Tiếng Việt ở đây", "tieng viet o day"),
            // An accent of its own.
            ("Cafe\u{301}", "café"),
            ("Ёлка", "елка"),
            // Letters that are not only accented ones, in one character and in several.
            ("Чаи\u{306}ка", "чайка"),
            ("カ\u{3099}", "が"),
            ("\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}", "한글"),
            // With vowels, with another alef and with a long line.
            ("مُحَمَّد", "محمد"),
            ("أكتوبر", "اكتوبر"),
            ("کتابـــی", "كتابي"),
            ("نیم\u{200c}فاصله", "نیمفاصله"),
            ("שָׁלוֹם", "שלום"),
            ("カタカナ", "かたかな"),
            ("ＡＢＣ１２", "abc12"),
            ("٢٠٢٦", "2026"),
        ] {
            assert_eq!(fold(a), fold(b));
        }
        // These are other letters and not marks.
        for (a, b) in [("नाम", "नम"), ("하나", "하니"), ("й", "и"), ("が", "か")] {
            assert_ne!(fold(a), fold(b));
        }
        let places: Vec<_> = letters("Cafe\u{301} ß!").collect();
        assert_eq!(places, [(0, 'c'), (1, 'a'), (2, 'f'), (3, 'e'), (6, ' '), (7, 's'), (7, 's'), (9, '!')]);
    }
}
