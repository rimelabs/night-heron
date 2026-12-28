//! What `dropped::dropped` finds dropped, over the fake grammar.

use night_heron_normalizer::Normalized;
use night_heron_normalizer::dropped::Dropped;
use night_heron_normalizer::structure::envelope::{
    CodepointRange, FallbackPolicy, Outcome, SentenceToken, UnverbalizableReason,
};
use night_heron_normalizer::testing::toy_grammar::fake_grammar;

/// What `normalized` drops.
fn dropped(normalized: &Normalized) -> Vec<Dropped> {
    night_heron_normalizer::dropped::dropped(&normalized.analysis, &normalized.tables)
}

#[test]
fn a_letter_number_or_symbol_nothing_says_is_dropped() {
    let said = fake_grammar().normalize("Café seats 48.").unwrap();
    assert_eq!(dropped(&said), []);
    // A region that speaks nothing (`$$`, `C♯`'s `♯`) drops what it holds.
    let mut silent = said.clone();
    if let Outcome::Spoken { words } = &mut silent.analysis.spans[0].outcome {
        words.clear();
    }
    let region = CodepointRange::new(11, 13);
    assert_eq!(
        dropped(&silent),
        [('4', 11), ('8', 12)].map(|(character, at)| Dropped {
            at,
            character,
            token: region,
        })
    );
    // A mark said as nothing drops a symbol (`5|6`), never a mark (`_`).
    let marked = |mark: &str| {
        let mut marked = said.clone();
        marked.analysis.input = format!("Café seats 48{mark}");
        if let Some(SentenceToken::Punctuation { mark: last, .. }) =
            marked.analysis.tokens.last_mut()
        {
            *last = mark.to_string();
        }
        dropped(&marked)
    };
    assert_eq!(
        marked("|"),
        [Dropped {
            at: 13,
            character: '|',
            token: CodepointRange::new(13, 14),
        }]
    );
    assert_eq!(marked("_"), []);
}

/// A region whose structure says one `+` and leaves the next unsaid (`+48+`)
/// drops the unsaid one, never the said one.
#[test]
fn the_symbol_a_region_leaves_unsaid_is_the_one_dropped() {
    use night_heron_normalizer::structure::node::{Core, Node, Sequence, Text};
    let mut said = fake_grammar().normalize("Café seats 48.").unwrap();
    said.analysis.input = "Café seats +48+.".to_string();
    let plus = Text::symbol("+");
    let sequence = Node::new(Core::Sequence(Sequence {
        items: vec![
            Node::new(Core::Text(Text {
                reading: Some("plus".to_string()),
                ..plus.clone()
            })),
            said.analysis.spans[0].candidates[0].node.clone(),
            Node::new(Core::Text(plus)),
        ],
    }));
    let region = CodepointRange::new(11, 15);
    let span = &mut said.analysis.spans[0];
    span.range = region;
    span.candidates[0].node = sequence;
    for token in &mut said.analysis.tokens {
        match token {
            SentenceToken::Span { range, .. } => *range = region,
            SentenceToken::Punctuation { range, .. } => *range = CodepointRange::new(15, 16),
            _ => {}
        }
    }
    assert_eq!(
        dropped(&said),
        [Dropped {
            at: 14,
            character: '+',
            token: region,
        }]
    );
    // A region that cannot be spoken ships its written text, both `+` kept.
    said.analysis.spans[0].outcome = Outcome::Unverbalizable {
        reason: UnverbalizableReason::NoPath {
            type_name: "Sequence".to_string(),
        },
        policy_applied: FallbackPolicy::ShipWrittenForm,
    };
    assert_eq!(dropped(&said), []);
}

/// A head written after its number (`+48+`, the head the second `+`) is
/// found in written order: the silent head drops the second `+`, never the
/// number's first.
#[test]
fn a_head_after_its_number_is_found_in_written_order() {
    use night_heron_normalizer::structure::node::{Core, HeadedNumber, Node, Text};
    use night_heron_normalizer::structure::vocabulary::HeadPosition;
    let mut said = fake_grammar().normalize("Café seats 48.").unwrap();
    said.analysis.input = "Café seats +48+.".to_string();
    let plus = Text::symbol("+");
    let headed = Node::new(Core::HeadedNumber(HeadedNumber {
        heads: vec![Node::new(Core::Text(plus.clone()))],
        numbers: vec![
            Node::new(Core::Text(Text {
                reading: Some("plus".to_string()),
                ..plus
            })),
            said.analysis.spans[0].candidates[0].node.clone(),
        ],
        coordinators: Vec::new(),
        head_position: HeadPosition::After,
    }));
    let region = CodepointRange::new(11, 15);
    let span = &mut said.analysis.spans[0];
    span.range = region;
    span.candidates[0].node = headed;
    for token in &mut said.analysis.tokens {
        match token {
            SentenceToken::Span { range, .. } => *range = region,
            SentenceToken::Punctuation { range, .. } => *range = CodepointRange::new(15, 16),
            _ => {}
        }
    }
    assert_eq!(
        dropped(&said),
        [Dropped {
            at: 14,
            character: '+',
            token: region,
        }]
    );
}
