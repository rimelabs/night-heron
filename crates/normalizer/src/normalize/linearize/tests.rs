use super::*;
use crate::normalize::*;
use night_heron_structure::envelope::Candidate;

#[test]
fn a_hyphen_between_a_span_and_a_word_joins_them() {
    // `19th-century`: the hyphen glued between a read span and the word
    // after it joins them; between two spans (`3-4`), spaced (`19th -
    // century`), before a digit word or before a span (`micro-02a`) it
    // stays the mark.
    let catalogues = crate::testing::toy_grammar::tables("linearizer_table\tcompound_hyphen\t-\n");
    let joining = Linearization::of(&catalogues);
    let tokens = |sentence: &str, kinds: &[(char, usize, usize)]| {
        let input: Vec<char> = sentence.chars().collect();
        let tokens: Vec<SentenceToken> = kinds
            .iter()
            .map(|&(kind, start, end)| {
                let range = CodepointRange::new(start, end);
                match kind {
                    'S' | 'H' => SentenceToken::Span {
                        range,
                        span_index: usize::from(kind == 'H'),
                        space_after: false,
                    },
                    '-' => SentenceToken::Punctuation {
                        range,
                        mark: "-".to_string(),
                        attached_to_previous: true,
                        pause: PauseHint::default(),
                        space_after: false,
                        role: None,
                    },
                    _ => SentenceToken::Word {
                        range,
                        text: input[start..end].iter().collect(),
                        space_after: false,
                    },
                }
            })
            .collect();
        // The hyphen's region says the pause ([`ten_to_noon`]'s second).
        let analysis = SentenceAnalysis {
            input: sentence.to_string(),
            tokens,
            ..ten_to_noon(night_heron_structure::node::Text::symbol("-"))
        };
        joins_compound(&analysis, 1, joining)
    };
    assert!(tokens(
        "19th-century",
        &[('S', 0, 4), ('-', 4, 5), ('W', 5, 12)]
    ));
    assert!(!tokens(
        "micro-02a",
        &[('W', 0, 5), ('-', 5, 6), ('S', 6, 9)]
    ));
    assert!(!tokens("3-4", &[('S', 0, 1), ('-', 1, 2), ('S', 2, 3)]));
    assert!(!tokens(
        "19th - c",
        &[('S', 0, 4), ('-', 5, 6), ('W', 7, 8)]
    ));
    assert!(!tokens("19th-2a", &[('S', 0, 4), ('-', 4, 5), ('W', 5, 7)]));
    // A hyphen the sentence keeps as a region of its own joins too.
    assert!(tokens(
        "19th-century",
        &[('S', 0, 4), ('H', 4, 5), ('W', 5, 12)]
    ));
    assert!(!tokens(
        "19th/century",
        &[('S', 0, 4), ('H', 4, 5), ('W', 5, 12)]
    ));
    // A grammar that names no joining mark keeps the pause, and so does one
    // whose language writes no spaces (ja `15-ケース`).
    let empty = crate::testing::toy_grammar::tables("");
    let unspaced = Linearization {
        word_separator: WordSeparator::None,
        ..joining
    };
    let analysis = SentenceAnalysis {
        input: "19th-century".to_string(),
        tokens: vec![
            SentenceToken::Span {
                range: CodepointRange::new(0, 4),
                span_index: 0,
                space_after: false,
            },
            SentenceToken::Span {
                range: CodepointRange::new(4, 5),
                span_index: 1,
                space_after: false,
            },
            SentenceToken::Word {
                range: CodepointRange::new(5, 12),
                text: "century".to_string(),
                space_after: false,
            },
        ],
        ..ten_to_noon(night_heron_structure::node::Text::symbol("-"))
    };
    assert!(joins_compound(&analysis, 1, joining));
    assert!(!joins_compound(&analysis, 1, Linearization::of(&empty)));
    assert!(!joins_compound(&analysis, 1, unspaced));
}

/// A span over `start..end` that chose `node`, said `said`, from token
/// `token`.
fn spoken_span(
    start: usize,
    end: usize,
    node: night_heron_structure::node::Node,
    said: &str,
    token: usize,
) -> AnalyzedSpan {
    {
        let candidate = Candidate {
            signature: night_heron_structure::signature::signature(&node),
            node,
            source: CandidateSource {
                tier: CandidateTier::Analysis,
                grammar_weight: 0.0,
                grammar_weight_delta: 0.0,
                grammar_rank: 0,
                rows: Some(Vec::new()),
            },
            prior: 0.0,
            model_score: None,
        };
        AnalyzedSpan {
            range: CodepointRange::new(start, end),
            candidates: vec![candidate],
            decision: Decision {
                status: DecisionStatus::Uncontested,
                chosen: Some(0),
                decider: Decider::GrammarDefault,
                margin: None,
                nearest_rival: None,
            },
            outcome: Outcome::Spoken {
                words: said
                    .split(' ')
                    .map(|word| SpokenWord {
                        text: word.to_string(),
                        source_token: token,
                        pause_after: PauseHint::default(),
                    })
                    .collect(),
            },
            links: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}

/// `10am-noon` as three tokens: the time, the hyphen as a region of its
/// own that chose `hyphen`, and the word `noon`.
fn ten_to_noon(hyphen: night_heron_structure::node::Text) -> SentenceAnalysis {
    use night_heron_structure::node::{Core, Node};
    let span = spoken_span;
    let said = if hyphen.reading.is_some() { "to" } else { "," };
    let time = night_heron_structure::marshal::from_quark(
        &"<TemporalName> @hour 10 @meridiem am </>".parse().unwrap(),
        night_heron_structure::marshal::Strictness::Strict,
    )
    .unwrap();
    SentenceAnalysis {
        language: "en".to_string(),
        input: "10am-noon".to_string(),
        status: AnalysisStatus::Ok,
        tokens: vec![
            SentenceToken::Span {
                range: CodepointRange::new(0, 4),
                span_index: 0,
                space_after: false,
            },
            SentenceToken::Span {
                range: CodepointRange::new(4, 5),
                span_index: 1,
                space_after: false,
            },
            SentenceToken::Word {
                range: CodepointRange::new(5, 9),
                text: "noon".to_string(),
                space_after: false,
            },
        ],
        spans: vec![
            span(0, 4, time, "ten A-M", 0),
            span(4, 5, Node::new(Core::Text(hyphen)), said, 1),
        ],
        provenance: AnalysisProvenance {
            grammar_version: String::new(),
            label_space_version: String::new(),
            model_version: None,
        },
        diagnostics: Vec::new(),
    }
}

/// Two years of a row (`Census 2008 2007`), whitespace or `between` the
/// two.
fn two_years(between: &str) -> SentenceAnalysis {
    let year = |year: &str| {
        night_heron_structure::marshal::from_quark(
            &format!("<TemporalName> @year {year} </>").parse().unwrap(),
            night_heron_structure::marshal::Strictness::Strict,
        )
        .unwrap()
    };
    let second = 11 + between.chars().count();
    SentenceAnalysis {
        language: "en".to_string(),
        input: format!("Census 2008{between}2007"),
        status: AnalysisStatus::Ok,
        tokens: vec![
            SentenceToken::Word {
                range: CodepointRange::new(0, 6),
                text: "Census".to_string(),
                space_after: true,
            },
            SentenceToken::Span {
                range: CodepointRange::new(7, 11),
                span_index: 0,
                space_after: between.chars().all(char::is_whitespace),
            },
            SentenceToken::Span {
                range: CodepointRange::new(second, second + 4),
                span_index: 1,
                space_after: false,
            },
        ],
        spans: vec![
            spoken_span(7, 11, year("2008"), "two thousand eight", 1),
            spoken_span(second, second + 4, year("2007"), "two thousand seven", 2),
        ],
        provenance: AnalysisProvenance {
            grammar_version: String::new(),
            label_space_version: String::new(),
            model_version: None,
        },
        diagnostics: Vec::new(),
    }
}

/// The pause between two numbers of a row stands only where whitespace
/// alone parts them.
#[test]
fn numbers_of_a_row_parted_by_whitespace_take_the_pause() {
    let catalogues = crate::testing::toy_grammar::tables(
        "linearizer_table\tnumbers_in_rows\tTemporalName.year\nlinearizer_table\tpause_mark\t-\n",
    );
    let rows = Linearization::of(&catalogues);
    assert_eq!(
        linearize(&two_years(" "), rows),
        "Census two thousand eight, two thousand seven"
    );
    assert_eq!(
        linearize(&two_years("\u{a0}"), rows),
        "Census two thousand eight, two thousand seven"
    );
    // A word joiner (U+2060) is no whitespace: no pause.
    assert!(!linearize(&two_years("\u{2060}"), rows).contains(','));
}

#[test]
fn a_hyphen_region_that_says_a_word_keeps_it_before_a_word() {
    let catalogues = crate::testing::toy_grammar::tables("linearizer_table\tcompound_hyphen\t-\n");
    let spaced = Linearization::of(&catalogues);
    let hyphen = night_heron_structure::node::Text::symbol("-");
    // The bare mark joins the compound, never the pause.
    assert_eq!(
        linearize(&ten_to_noon(hyphen.clone()), spaced),
        "ten A-M-noon"
    );
    // A reading the region chose stays said.
    let to = night_heron_structure::node::Text {
        reading: Some("to".to_string()),
        ..hyphen
    };
    assert_eq!(linearize(&ten_to_noon(to), spaced), "ten A-M to noon");
}

#[test]
fn only_two_pieces_of_a_reading_cut_a_word() {
    // `mün.com` read `m` and a host cuts the word; the two words one structure
    // says of the host `foodnetwork.com` do not.
    let span = |quark: String| {
        let node = night_heron_structure::marshal::from_quark(
            &quark.parse().unwrap(),
            night_heron_structure::marshal::Strictness::Strict,
        )
        .unwrap();
        spoken_span(0, 1, node, "", 0)
    };
    let host = |host: &str| {
        format!(
            "<Identifier> @scheme electronic @electronic_kind domain @host {host} @host com </>"
        )
    };
    let cut = format!(
        "<Sequence> @item <Text> @words m </> @item {} </>",
        host("ün")
    );
    assert!(cuts_word(&span(cut), "m", "ün"));
    let site = format!(
        "<Sequence> @item {} @item <Text> @words site </> </>",
        host("foodnetwork")
    );
    assert!(!cuts_word(&span(site), "food", "network"));
}

/// `input` read as `parts`, each its written text and, for a region, the
/// words it is spoken as; a piece with no words is a written word. Pieces
/// are written apart where `spaced` and glued otherwise.
fn pieces_of(parts: &[(&str, Option<&str>, bool)]) -> SentenceAnalysis {
    let text = night_heron_structure::node::Text::symbol("x");
    let node =
        night_heron_structure::node::Node::new(night_heron_structure::node::Core::Text(text));
    let mut input = String::new();
    let mut tokens = Vec::new();
    let mut spans = Vec::new();
    for (at, (written, said, spaced)) in parts.iter().enumerate() {
        let start = input.chars().count();
        input.push_str(written);
        let end = input.chars().count();
        let range = CodepointRange::new(start, end);
        match said {
            Some(said) => {
                spans.push(spoken_span(start, end, node.clone(), said, at));
                tokens.push(SentenceToken::Span {
                    range,
                    span_index: spans.len() - 1,
                    space_after: *spaced,
                });
            }
            None => tokens.push(SentenceToken::Word {
                range,
                text: written.to_string(),
                space_after: *spaced,
            }),
        }
        if *spaced {
            input.push(' ');
        }
    }
    SentenceAnalysis {
        language: "en".to_string(),
        input,
        status: AnalysisStatus::Ok,
        tokens,
        spans,
        provenance: AnalysisProvenance {
            grammar_version: String::new(),
            label_space_version: String::new(),
            model_version: None,
        },
        diagnostics: Vec::new(),
    }
}

/// A region attaches at each edge as the words it is spoken as: one that is
/// a single mark as that mark, on both sides; one of several words by a
/// closing mark it opens with and an opening mark it ends with.
#[test]
fn a_region_attaches_at_each_edge_as_its_words_do() {
    let tables = crate::testing::toy_grammar::tables("");
    let marks = Linearization::of(&tables);
    // A region that is one opening mark hugs the word after it, and one that
    // is a closing mark the word before it.
    let bracketed = pieces_of(&[
        ("see", None, true),
        ("(", Some("("), true),
        ("here", None, true),
        (")", Some(")"), false),
    ]);
    assert_eq!(linearize(&bracketed, marks), "see (here)");
    // A region of several words that ends with an opening mark hugs the word
    // after it; one that opens with a closing mark hugs the word before it.
    let edges = pieces_of(&[
        ("a", None, false),
        ("b", Some(", and ("), true),
        ("c", None, false),
    ]);
    assert_eq!(linearize(&edges, marks), "a, and (c");
    // Each edge on its own: a closing mark first attaches only before, an
    // opening mark last only after.
    let leading = pieces_of(&[
        ("a", None, false),
        ("b", Some(", and"), true),
        ("c", None, false),
    ]);
    assert_eq!(linearize(&leading, marks), "a, and c");
    let trailing = pieces_of(&[
        ("a", None, true),
        ("b", Some("and ("), true),
        ("c", None, false),
    ]);
    assert_eq!(linearize(&trailing, marks), "a and (c");
}
