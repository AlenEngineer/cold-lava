//! How every search a person types folds the words on both sides (`search_key`), and where in a
//! text it found them (`found_in`).

use crate::model::Stretch;
use icu_normalizer::DecomposingNormalizerBorrowed;
use std::ops::Range;

/// Lowercase, without what a person leaves out typing a word: a letter's accents (the marks
/// U+0300 to U+036F it decomposes into, so `ř` is `r`), the stroke of `ø`, and ʻokina. Every
/// user-facing search folds both sides with it, one character at a time.
pub(crate) fn search_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        // ASCII only lowercases: a stretch of it is copied and lowercased at once.
        let ascii = (rest.bytes().position(|b| !b.is_ascii())).unwrap_or(rest.len());
        let start = out.len();
        out.push_str(&rest[..ascii]);
        out[start..].make_ascii_lowercase();
        let mut chars = rest[ascii..].chars();
        if let Some(c) = chars.next() {
            fold_wide(c, &mut out);
        }
        rest = chars.as_str();
    }
    out
}

/// `text` in stretches, each place it holds one of `keys` (folded, as `search_key` folds `text`)
/// found; none when it holds none.
pub(crate) fn found_in(text: &str, keys: &[&str]) -> Vec<Stretch> {
    let keys: Vec<&str> = keys.iter().copied().filter(|key| !key.is_empty()).collect();
    if keys.is_empty() {
        return Vec::new();
    }
    // `text` folded, and where in `text` the character each folded byte comes from starts.
    let (folded, from) = if text.is_ascii() {
        // Most lines: folded, ASCII is only lowercased, each byte where it was.
        (text.to_ascii_lowercase(), (0..=text.len()).collect())
    } else {
        let mut folded = String::with_capacity(text.len());
        let mut from = Vec::with_capacity(text.len() + 1);
        for (at, c) in text.char_indices() {
            fold(c, &mut folded);
            from.resize(folded.len(), at);
        }
        from.push(text.len());
        (folded, from)
    };
    // A stretch found takes in whole characters: the one its last folded byte comes from, and
    // those after it that fold to nothing, as an accent written apart.
    let end_of = |last: usize| {
        let char_at = from[last];
        let after = char_at + text[char_at..].chars().next().map_or(0, char::len_utf8);
        from[last + 1].max(after)
    };
    let mut found: Vec<Range<usize>> = (keys.iter())
        .flat_map(|key| folded.match_indices(key))
        .map(|(at, key)| from[at]..end_of(at + key.len() - 1))
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    found.sort_unstable_by_key(|at| at.start);
    let mut stretches = Vec::new();
    let mut read = 0;
    for at in found {
        if at.start > read {
            stretches.push(Stretch::Text {
                text: text[read..at.start].to_string(),
            });
        }
        let start = at.start.max(read);
        if at.end > start {
            match stretches.last_mut() {
                Some(Stretch::Found { found }) if start == read => {
                    found.push_str(&text[start..at.end]);
                }
                _ => stretches.push(Stretch::Found {
                    found: text[start..at.end].to_string(),
                }),
            }
            read = at.end;
        }
    }
    if read < text.len() {
        stretches.push(Stretch::Text {
            text: text[read..].to_string(),
        });
    }
    stretches
}

/// `c` folded as `search_key` folds it, onto `out`.
fn fold(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
    } else {
        fold_wide(c, out);
    }
}

/// `c`, not ASCII, folded onto `out`: decomposed, without its accents.
fn fold_wide(c: char, out: &mut String) {
    const NFD: DecomposingNormalizerBorrowed = DecomposingNormalizerBorrowed::new_nfd();
    for c in NFD.normalize_iter(std::iter::once(c)) {
        match c {
            '\u{0300}'..='\u{036F}' | 'ʻ' => {}
            'ø' | 'Ø' => out.push('o'),
            c => out.extend(c.to_lowercase()),
        }
    }
}
