//! The order a person expects of names.
//!
//! Follows the Unicode collation order for English: punctuation, then digits, then letters;
//! accents count only between names that are otherwise equal, and capitals only after that. A
//! complete implementation would add over a megabyte to the app for the sake of sorting folders.

use icu_normalizer::DecomposingNormalizerBorrowed;
use std::cmp::Ordering;

/// What Unicode puts before the digits, in its order.
const BEFORE_DIGITS: &str = "\t\n\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// Compares as the name it was made from. A field decides only when those before it are equal.
#[derive(Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    letters: Vec<(u8, u32)>,
    accents: Vec<Vec<char>>,
    capitals: Vec<bool>,
}

pub fn compare(a: &str, b: &str) -> Ordering {
    key(a).cmp(&key(b))
}

pub fn key(name: &str) -> Key {
    let mut key = Key::default();
    for letter in DecomposingNormalizerBorrowed::new_nfd().normalize_iter(name.chars()) {
        if matches!(letter, '\u{300}'..='\u{36F}') {
            if let Some(accents) = key.accents.last_mut() {
                accents.push(letter);
            }
            continue;
        }
        let lower = letter.to_lowercase().next().unwrap_or(letter);
        key.letters.push(match BEFORE_DIGITS.find(letter) {
            Some(place) => (0, place as u32),
            None if !letter.is_alphanumeric() => (1, letter.into()),
            None if letter.is_numeric() => (2, letter.into()),
            None => (3, lower.into()),
        });
        key.accents.push(Vec::new());
        key.capitals.push(lower != letter);
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stand_in_the_order_a_person_expects() {
        // Each stands before the next. The order is that of `localeCompare` in English.
        let order = [
            "_under", "-dash", "(odd)", "$money", "10", "9", "a", "a b", "a_b", "a-b", "a.b",
            "a/b", "A/b", "ab", "B", "ba", "resume", "Resume", "résumé", "resumes", "z", "éclair",
            "ж", "あ", "代码", "项目",
        ];
        let mut sorted = order;
        sorted.reverse();
        sorted.sort_by(|a, b| compare(a, b));
        let mut expected = order.to_vec();
        // An accented letter stands with its plain one, not after `z`.
        let accented = expected.remove(expected.iter().position(|name| *name == "éclair").unwrap());
        let after = expected.iter().position(|name| *name == "ba").unwrap();
        expected.insert(after + 1, accented);
        assert_eq!(sorted.to_vec(), expected);
    }
}
