use super::{pause_for, sentence_tokens};
use crate::classify::paths::TokenKind;
use crate::classify::tests::{best_path, node_kind, parsed, ranges};
use crate::classify::*;

#[test]
fn a_marks_pause_is_its_unicode_class() {
    for (mark, pause) in [
        (".", PauseHint::Long),
        ("？", PauseHint::Long),
        ("–", PauseHint::Medium),
        ("-", PauseHint::Medium),
        (",", PauseHint::Short),
        (";", PauseHint::Short),
        (":", PauseHint::Short),
        ("、", PauseHint::Short),
        ("(", PauseHint::None),
    ] {
        assert_eq!(pause_for(mark), pause, "{mark}");
    }
}

/// A mark read from whitespace alone has an empty span; at a region's
/// edge it stays a mark of its own, before or after the region, while an
/// empty-span node there is the region's (`ランチセット\n980円\n次へ`).
#[test]
fn an_empty_mark_at_a_regions_edge_stays_outside_it() {
    let best = best_path(vec![
        parsed(TokenKind::Word("ランチセット".into()), 0, 6),
        parsed(TokenKind::Mark("\u{2424}".into()), 7, 7),
        parsed(node_kind("Quantity"), 7, 11),
        parsed(TokenKind::Mark("\u{2424}".into()), 11, 11),
        parsed(node_kind("Text"), 11, 11),
        parsed(TokenKind::Word("次へ".into()), 12, 14),
    ]);
    let tokens = sentence_tokens(&best, &ranges(&[(7, 11)]), &[], |_| None);
    let kinds: Vec<&str> = tokens
        .iter()
        .map(|token| match token {
            SentenceToken::Word { .. } => "word",
            SentenceToken::Punctuation { .. } => "mark",
            SentenceToken::Span { .. } => "span",
            SentenceToken::Directive { .. } => "directive",
        })
        .collect();
    assert_eq!(kinds, ["word", "mark", "span", "mark", "word"]);
}
