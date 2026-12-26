//! Finds commands by a few of their letters.

use std::ops::Range;

/// What the first letter of a word is worth, since those are what people type to abbreviate.
const WORD: i32 = 10;
/// The same for the first letter of the whole text.
const FIRST: i32 = 14;
/// What a letter right after the one before is worth.
const RUN: i32 = 16;
/// How much letters in between take away, the first of them and every other one.
const GAP: i32 = 4;
const MORE: i32 = 1;

/// What the user has typed. Every word of it has to be found, in any order.
pub(super) struct Query(Vec<Vec<char>>);

/// How well a query fits, and which bytes of the texts it was found in.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Hit {
    pub score: i32,
    pub label: Vec<Range<usize>>,
    pub path: Vec<Range<usize>>,
}

struct Letter {
    at: usize,
    folded: char,
    bonus: i32,
}

/// Lower case and without accents, so that `uber` finds `Über`.
fn fold(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì'..='ï' | 'ī' | 'į' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        _ => c,
    }
}

fn letters(text: &str) -> Vec<Letter> {
    let mut before = None::<char>;
    let mut all = Vec::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        let begins =
            c.is_alphanumeric() && before.is_none_or(|b| !b.is_alphanumeric() || b.is_lowercase() && c.is_uppercase());
        let bonus = match before {
            None => FIRST,
            _ if begins => WORD,
            _ => 0,
        };
        all.push(Letter { at, folded: fold(c), bonus });
        before = Some(c);
    }
    all
}

/// Finds the letters of `word` in this order where they are worth most. Returns that and
/// where they are.
fn find(word: &[char], text: &[Letter]) -> Option<(i32, Vec<usize>)> {
    let mut rest = text.iter();
    if !word.iter().all(|w| rest.any(|l| l.folded == *w)) {
        return None;
    }
    // For every letter of the word, what it is worth to find it at each place, given the best
    // places for those before it, and the place of the one before.
    const NONE: i32 = i32::MIN / 2;
    let n = text.len();
    let mut worth = vec![(NONE, 0); word.len() * n];
    for (i, w) in word.iter().enumerate() {
        // The best way to get here with letters in between.
        let mut apart = (NONE, 0);
        for j in i..n {
            let before = |j: usize| worth[(i - 1) * n + j].0;
            let mut best = (0, 0);
            if i > 0 {
                apart.0 -= MORE;
                if j >= 2 && before(j - 2) - GAP > apart.0 {
                    apart = (before(j - 2) - GAP, j - 2);
                }
                let next = before(j - 1) + RUN;
                best = if next >= apart.0 { (next, j - 1) } else { apart };
            }
            if text[j].folded == *w && best.0 > NONE / 2 {
                worth[i * n + j] = (best.0 + text[j].bonus, best.1);
            }
        }
    }
    let last = &worth[(word.len() - 1) * n..];
    let mut at = (0..n).max_by_key(|j| (last[*j].0, std::cmp::Reverse(*j)))?;
    let score = last[at].0;
    let mut places = vec![at; word.len()];
    for i in (1..word.len()).rev() {
        at = worth[i * n + at].1;
        places[i - 1] = at;
    }
    Some((score, places))
}

/// Joins the letters at `places` to parts of the text.
fn parts(text: &str, letters: &[Letter], mut places: Vec<usize>) -> Vec<Range<usize>> {
    places.sort_unstable();
    places.dedup();
    let mut parts: Vec<Range<usize>> = Vec::new();
    for p in places {
        let start = letters[p].at;
        let end = letters.get(p + 1).map_or(text.len(), |l| l.at);
        match parts.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => parts.push(start..end),
        }
    }
    parts
}

impl Query {
    pub fn new(typed: &str) -> Self {
        Query(typed.split_whitespace().map(|w| w.chars().map(fold).collect()).collect())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Looks for every word in `label`, and in the path if it is not there.
    pub fn rank(&self, label: &str, path: impl Fn() -> String) -> Option<Hit> {
        let (in_label, mut in_path) = (letters(label), None);
        let mut score = 0;
        let mut places = (Vec::new(), Vec::new());
        for word in &self.0 {
            if let Some((s, at)) = find(word, &in_label) {
                score += s;
                places.0.extend(at);
            } else {
                let (_, letters) = in_path.get_or_insert_with(|| {
                    let path = path();
                    let letters = letters(&path);
                    (path, letters)
                });
                let (s, at) = find(word, letters)?;
                // Whoever types the name of a menu wants something in it.
                score += s * 3 / 4;
                places.1.extend(at);
            }
        }
        let path = in_path.map_or(Vec::new(), |(path, l)| parts(&path, &l, places.1));
        Some(Hit { score, label: parts(label, &in_label, places.0), path })
    }
    /// The least that a hit has to reach next to the `best` one. Whoever types `copy` does
    /// not mean "Close other pages by yourself".
    pub fn least(best: i32) -> i32 {
        best - best.abs() * 35 / 100
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is found for `typed`, best first, with the letters that were found in brackets.
    fn found(typed: &str, labels: &[&str]) -> Vec<String> {
        let q = Query::new(typed);
        let mut hits: Vec<_> = labels.iter().filter_map(|l| Some((q.rank(l, String::new)?, l))).collect();
        hits.sort_by_key(|(h, l)| (-h.score, l.len()));
        let best = hits.first().map_or(0, |h| h.0.score);
        hits.retain(|h| h.0.score >= Query::least(best));
        let show = |(h, l): (Hit, &&str)| {
            let mut s = l.to_string();
            for r in h.label.iter().rev() {
                s.insert(r.end, ']');
                s.insert(r.start, '[');
            }
            s
        };
        hits.into_iter().map(show).collect()
    }

    #[test]
    fn the_best_place_is_found() {
        assert_eq!(
            found("save", &["Save as…", "Save", "Autosave", "Select a verse"]),
            ["[Save]", "[Save] as…", "Auto[save]"]
        );
        // The first letters of words.
        assert_eq!(found("nw", &["New window", "Renew", "Answer"]), ["[N]ew [w]indow"]);
        assert_eq!(found("nwi", &["Unwind", "New window"]), ["[N]ew [wi]ndow", "U[nwi]nd"]);
        assert_eq!(found("gdef", &["Go to definition"]), ["[G]o to [def]inition"]);
        // A whole word counts more than letters here and there, wherever it is.
        assert_eq!(found("file", &["Fill in later", "Open file"])[0], "Open [file]");
        assert_eq!(found("ex", &["Next", "Export"])[0], "[Ex]port");
    }

    #[test]
    fn words_come_in_any_order_and_can_name_the_menu() {
        assert_eq!(found("window new", &["New window", "New tab"]), ["[New] [window]"]);
        let hit = Query::new("sort name").rank("Name", || "View › Sort by".into()).unwrap();
        assert_eq!((&hit.label[0], &hit.path[0]), (&(0..4), &(9..13)));
        assert_eq!(Query::new("sort size").rank("Name", || "View › Sort by".into()), None);
    }

    #[test]
    fn accents_and_case_do_not_matter() {
        assert_eq!(found("uber", &["Über diese App"]), ["[Über] diese App"]);
        assert_eq!(found("OFFNEN", &["Datei öffnen"]), ["Datei [öffnen]"]);
        assert_eq!(found("öff", &["Datei öffnen"]), ["Datei [öff]nen"]);
        assert_eq!(found("新し", &["新しいウィンドウ"]), ["[新し]いウィンドウ"]);
        assert!(found("x", &["", "…"]).is_empty());
    }
}
