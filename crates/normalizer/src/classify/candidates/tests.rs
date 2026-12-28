use super::*;
use crate::classify::paths::{ParsedPath, ParsedToken, TokenKind};
use crate::classify::refusal::Readings;
use crate::classify::tests::{drawn, fake_classifier_grammar, parsed, ranked_path};
use crate::normalize::Linearization;
use night_heron_quark as quark;
use night_heron_structure::InvariantViolation;
use night_heron_structure::constraints::Rule;

/// A path of one node over `0..3`.
fn node_path(rank: u32, node: &str) -> ParsedPath {
    ParsedPath {
        rank,
        weight: f64::from(rank),
        tokens: vec![ParsedToken {
            kind: TokenKind::Node(node.parse().unwrap()),
            range: CodepointRange::new(0, 3),
        }],
        rows: Some(Vec::new()),
    }
}

const FALLING: &str =
    "<Interval> @from <Quantity> @integer 5 </> @to <Quantity> @integer 3 </> </>";

#[test]
fn a_refused_path_is_dropped_where_another_is_admitted() {
    let grammar = fake_classifier_grammar(|_, _| Vec::new());
    let count = "<Quantity> @integer 53 </>";
    let ranks = |paths: &[ParsedPath]| -> Vec<u32> { paths.iter().map(|path| path.rank).collect() };
    let mut paths = Readings::from(vec![node_path(0, FALLING), node_path(1, count)]);
    let (dropped, checked, removed) = drop_refused(&grammar, &mut paths, &[]);
    assert_eq!(dropped, 1);
    assert_eq!(ranks(&paths), [1]);
    // The path dropped is returned with its rule.
    let removed: Vec<(u32, Refusal)> = removed
        .iter()
        .map(|(path, refusal)| (path.rank, *refusal))
        .collect();
    assert_eq!(removed, [(0, Refusal::StructuralRule)]);
    // Every structure read keeps its verdict, the dropped path's too.
    let codes: Vec<Vec<Rule>> = checked
        .iter()
        .map(|(_, violations)| violations.iter().map(|v| v.code).collect())
        .collect();
    assert_eq!(codes.len(), 2);
    assert!(codes.iter().any(|codes| codes.is_empty()));
    // Every path refused: each counted, none dropped.
    let mut paths = Readings::from(vec![node_path(0, FALLING), node_path(1, FALLING)]);
    assert_eq!(drop_refused(&grammar, &mut paths, &[]).0, 2);
    assert_eq!(ranks(&paths), [0, 1]);
}

// --------------------------------------------- checking the candidates

/// One run checks every region's candidates, and each verdict lands on
/// its own candidate past a candidate that does not marshal.
#[test]
fn the_sentences_candidates_are_checked_together_each_keeping_its_verdict() {
    let grammar = crate::testing::toy_grammar::fake_grammar();
    let mut regions = vec![
        vec![
            drawn("<Quantity> @integer 48 </>"),
            drawn("<HeadedNumber> @head <Text> @words Flight </> </>"),
            drawn("<Quantity> @integer 4 @magnitude 6 </>"),
        ],
        Vec::new(),
        vec![
            drawn("<Text> @written Dr. </>"),
            drawn("<Identifier> @scheme unknown @separator none @segment 48 </>"),
        ],
    ];
    check_drawn(&grammar, &mut regions, &mut Vec::new());
    let codes: Vec<Vec<Vec<Rule>>> = regions
        .iter()
        .map(|region| {
            region
                .iter()
                .map(|drawn| drawn.violations.iter().map(|v| v.code).collect())
                .collect()
        })
        .collect();
    assert!(regions[0][1].node.is_err());
    assert_eq!(
        codes,
        vec![
            vec![vec![], vec![], vec![Rule::N5]],
            vec![],
            vec![vec![Rule::B37], vec![]],
        ]
    );
}

/// A candidate the paths' check gave a verdict takes that verdict.
#[test]
fn a_candidate_already_checked_takes_its_verdict() {
    let grammar = crate::testing::toy_grammar::fake_grammar();
    let count = drawn("<Quantity> @integer 48 </>");
    let marked = InvariantViolation {
        code: Rule::N5,
        message: "the verdict given".into(),
    };
    let mut checked = vec![(count.node.as_ref().unwrap().clone(), vec![marked])];
    let other = drawn("<Quantity> @integer 49 </>");
    let mut regions = vec![vec![count, other]];
    check_drawn(&grammar, &mut regions, &mut checked);
    let messages: Vec<Vec<&str>> = regions[0]
        .iter()
        .map(|drawn| drawn.violations.iter().map(|v| &*v.message).collect())
        .collect();
    assert_eq!(messages, [vec!["the verdict given"], vec![]]);
}

/// A region draws from the kept paths its own judgement admits, never a
/// kept one it refuses, then from the dropped ones it admits, after every
/// kept path with their gaps kept.
#[test]
fn a_region_draws_only_the_paths_it_admits() {
    let path = |rank: u32, weight: f64| ParsedPath {
        rank,
        weight,
        tokens: Vec::new(),
        rows: Some(Vec::new()),
    };
    // Ranks 0 and 1 kept; 0 refused in the region; 2 and 3 dropped.
    let kept = [path(0, 1.0), path(1, 2.0)];
    let (two, three) = (path(2, 0.5), path(3, 1.5));
    let admitted = [&kept[1], &two, &three];
    let (drawn, below) = region_paths(&kept, &admitted);
    let ranks: Vec<u32> = drawn.iter().map(|path| path.rank).collect();
    assert_eq!(ranks, [1]);
    let below: Vec<(u32, f64)> = below.iter().map(|path| (path.rank, path.weight)).collect();
    assert_eq!(below, [(2, 3.0), (3, 4.0)]);
}

/// Where a stop may end the sentence before a word domain, the path that
/// reads it apart offers its region the stop as its mark
/// (`@symbol .`, the rendering as at base) with the classifier's
/// SentenceStop role on it, and the path that reads the domain offers the
/// domain; where it may not (`zoom.us/j/1`), the mark carries no role.
#[test]
fn a_stop_before_a_word_domain_offers_the_stop_and_the_domain() {
    let rows = ["it", "my", "us"]
        .map(|domain| format!("top_level_domain_table\t{domain}\tword\n"))
        .concat();
    let tables = crate::testing::toy_grammar::tables(&rows);
    let linearization = Linearization::of(&tables);
    let drawn = |sentence: &str, start: usize, end: usize, stop: usize| {
        let chars: Vec<char> = sentence.chars().collect();
        let quotations = crate::quotation::Quotations::of(&chars, linearization);
        let facts = refusal::Facts::of(&chars, &quotations, linearization);
        let codepoints = |range: quark::ByteRange| CodepointRange::new(range.start, range.end);
        let shapes =
            refusal::Shapes::new(&chars, &codepoints, linearization, &facts, &quotations, 0);
        let word = |from: usize, to: usize| {
            parsed(TokenKind::Word(chars[from..to].iter().collect()), from, to)
        };
        let text = |from: usize, to: usize| -> String { chars[from..to].iter().collect() };
        let apart = ranked_path(
            0,
            vec![
                word(start, stop),
                parsed(TokenKind::Mark(".".into()), stop, stop + 1),
                word(stop + 1, end),
            ],
        );
        let domain = ranked_path(
            1,
            vec![parsed(
                TokenKind::Node(
                    quark::Node::new("Identifier")
                        .field("scheme", "electronic")
                        .field("electronic_kind", "domain")
                        .field("host", text(start, stop).as_bytes())
                        .field("host", text(stop + 1, end).as_bytes()),
                ),
                start,
                end,
            )],
        );
        let region = CodepointRange::new(start, end);
        [apart, domain].map(|path| {
            let (wire, _, stop_items) =
                region_candidate(&path, region, &|at| shapes.mark_role(at)).unwrap();
            (wire.to_string(), stop_items)
        })
    };
    for (sentence, start, end, stop) in [
        ("I woke up just fine.my sister called.", 15, 22, 19),
        ("Visit example.it today.", 6, 16, 13),
    ] {
        let [(apart, stops), (domain, none)] = drawn(sentence, start, end, stop);
        assert!(apart.contains("@symbol ."), "{sentence}: {apart}");
        assert_eq!(stops, [(1, MarkRole::SentenceStop)], "{sentence}");
        assert!(domain.starts_with("<Identifier>"), "{sentence}: {domain}");
        assert!(none.is_empty());
    }
    let [(apart, stops), (domain, _)] = drawn("Go to zoom.us/j/1 now.", 6, 13, 10);
    assert!(apart.contains("@symbol ."), "{apart}");
    assert!(stops.is_empty());
    assert!(domain.starts_with("<Identifier>"), "{domain}");
}
