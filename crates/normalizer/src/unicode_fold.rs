//! The Unicode fold: a text's stylistic variants of ASCII folded to ASCII,
//! every other code point NFC-composed.
//!
//! Every code point is NFC-composed (so "é", "µ", "º", "²", "½" survive),
//! and only the blocks that are stylistic ASCII variants are NFKC-folded:
//! full-width forms, ligatures, mathematical alphanumerics and compatibility
//! punctuation ("Ｈ" → "H", "ﬁ" → "fi", "…" → "..."); the half-width forms
//! of that block fold too, to their full-width letters ("ｱ" → "ア",
//! "ﾍﾞ" → "ベ"). Full NFKC is avoided
//! because it also flattens the number glyphs ("2²" → "22"), changing
//! meaning. [`UnicodeFold`] holds the fold's options and deserializes from
//! their JSON object (`{"preserve_full_width_punctuation": true}`, every
//! field optional).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use unicode_blocks::{
    ALPHABETIC_PRESENTATION_FORMS, GENERAL_PUNCTUATION, HALFWIDTH_AND_FULLWIDTH_FORMS,
    MATHEMATICAL_ALPHANUMERIC_SYMBOLS, find_unicode_block,
};
use unicode_normalization::char::decompose_compatible;
use unicode_normalization::{UnicodeNormalization, is_nfkc};

/// The options of the fold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub struct UnicodeFold {
    /// Keep the full-width forms that fold to ASCII punctuation ("！？：")
    /// instead of folding them (ja).
    #[serde(default)]
    pub preserve_full_width_punctuation: bool,
    /// Fold the digits of the Arabic and Devanagari scripts and the Arabic
    /// decimal and group marks to ASCII ("٢٠٢٤-٢٥" → "2024-25", "११:०५" →
    /// "11:05", "١٫٨" → "1.8"), which the grammars read in every shape (hi,
    /// ar).
    #[serde(default)]
    pub fold_native_digits: bool,
}

impl UnicodeFold {
    /// Whether `text` holds anything the fold changes.
    pub fn changes(&self, text: &str) -> bool {
        !is_nfkc(text)
            || (self.fold_native_digits && text.chars().any(|c| native_ascii(c).is_some()))
    }

    /// Push what `code_point` folds to, before composition: its ASCII digit or
    /// mark, its compatibility decomposition, or itself.
    pub fn fold_code_point(&self, code_point: char, mut push: impl FnMut(char)) {
        if let Some(ascii) = native_ascii(code_point).filter(|_| self.fold_native_digits) {
            push(ascii);
        } else if should_fold(code_point, self.preserve_full_width_punctuation) {
            decompose_compatible(code_point, push);
        } else {
            push(code_point);
        }
    }

    /// `text` folded and NFC-composed.
    pub fn fold(&self, text: &str) -> String {
        if !self.changes(text) {
            return text.to_string();
        }
        let mut folded = String::with_capacity(text.len());
        for code_point in text.chars() {
            self.fold_code_point(code_point, |c| folded.push(c));
        }
        folded.nfc().collect()
    }
}

// The ASCII form of an Arabic-Indic, Extended Arabic-Indic or Devanagari
// digit, or of the Arabic decimal (U+066B) or thousands (U+066C) mark.
fn native_ascii(c: char) -> Option<char> {
    let digit = |zero: u32| char::from_digit(c as u32 - zero, 10);
    match c {
        '\u{0660}'..='\u{0669}' => digit(0x0660),
        '\u{06F0}'..='\u{06F9}' => digit(0x06F0),
        '\u{0966}'..='\u{096F}' => digit(0x0966),
        '\u{066B}' => Some('.'),
        '\u{066C}' => Some(','),
        _ => None,
    }
}

// The blocks NFKC-folded to ASCII; everything else is left to NFC.
fn should_fold(c: char, preserve_full_width_punctuation: bool) -> bool {
    match find_unicode_block(c) {
        Some(block) if block == HALFWIDTH_AND_FULLWIDTH_FORMS => {
            !(preserve_full_width_punctuation && folds_to_ascii_punctuation(c))
        }
        Some(block) => {
            block == ALPHABETIC_PRESENTATION_FORMS
                || block == MATHEMATICAL_ALPHANUMERIC_SYMBOLS
                || block == GENERAL_PUNCTUATION
        }
        None => false,
    }
}

// A full-width form is punctuation when its ASCII fold is all punctuation
// (letters and digits fold to alphanumerics instead).
fn folds_to_ascii_punctuation(c: char) -> bool {
    let mut all_punctuation = true;
    decompose_compatible(c, |d| all_punctuation &= d.is_ascii_punctuation());
    all_punctuation
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_full_width_forms_and_compatibility_punctuation() {
        let fold = UnicodeFold::default();
        assert_eq!(fold.fold("２０２６：Ｈ…ﬁ"), "2026:H...fi");
        assert_eq!(fold.fold("2² ½ é"), "2² ½ é");
    }

    #[test]
    fn keeps_full_width_punctuation_where_asked() {
        let fold = UnicodeFold {
            preserve_full_width_punctuation: true,
            ..UnicodeFold::default()
        };
        assert_eq!(fold.fold("９：００！ＡＢ"), "9：00！AB");
    }

    #[test]
    fn folds_native_digits_where_asked() {
        let fold = UnicodeFold {
            fold_native_digits: true,
            ..UnicodeFold::default()
        };
        assert_eq!(fold.fold("٢٠٢٤-٢٥ ११:०५ ١٫٨"), "2024-25 11:05 1.8");
        assert_eq!(UnicodeFold::default().fold("١٫٨"), "١٫٨");
    }

    #[test]
    fn reads_its_options_from_json() {
        let options: UnicodeFold = serde_json::from_str(r#"{"fold_native_digits": true}"#).unwrap();
        assert_eq!(
            options,
            UnicodeFold {
                preserve_full_width_punctuation: false,
                fold_native_digits: true,
            }
        );
        let defaults: UnicodeFold = serde_json::from_str("{}").unwrap();
        assert_eq!(defaults, UnicodeFold::default());
    }
}
