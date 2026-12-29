use super::candidates::{Drawn, Unread};
use super::paths::{
    ParsedPath, ParsedToken, TokenKind, byte_to_codepoint_map, directive_kind, reads, spans_read,
};
use super::refusal::words;
use super::search::{compose, search, without_glued_points};
use super::spans::merge_wording;
use super::unread_pieces::in_sentence_order;
use super::*;
use crate::backend::{Arc, Label, Lattice, Path};
use crate::normalize::Linearization;
use crate::number_format::{Group, NumberFormat};
use crate::testing::fake_backend::FakeTransducer;
use night_heron_quark as quark;
use night_heron_structure::marshal::{Strictness, from_quark, to_quark};

/// A number format: a decimal mark, a group mark and the primary and
/// secondary group sizes.
pub(super) fn format(decimal: char, group: char, primary: usize, secondary: usize) -> NumberFormat {
    NumberFormat {
        decimal,
        group: Group::Glued(group),
        primary,
        secondary,
    }
}

/// The row markers of [`fake_classifier_grammar`]'s symbol table.
const ROW_MARKERS: [(Label, &str); 3] = [
    (0x1F3000, "#row+9+\tQuantity{integer}\t\t"),
    (0x1F3001, "#row-9+\tQuantity{integer}\t\t"),
    (0x1F3002, "#row+(Symbol)\tText{symbol}\tmask\t"),
];

/// A grammar over the fake backend whose classifier answers every input
/// with `paths`, each built from labels named in the schema's symbol
/// table and [`ROW_MARKERS`], without the markers; it keeps its paths,
/// and its rows classifier answers with `paths` as they are.
pub(super) fn fake_classifier_grammar(
    paths: impl Fn(&dyn Fn(&str) -> Label, &[Label]) -> Vec<Path> + Send + Sync + 'static,
) -> Grammar {
    fake_classifier_grammar_with_tables(b"", paths)
}

/// Table rows naming the group mark and size the glued-comma rule reads.
const GROUPED: &[u8] = b"linearizer_table\tgroup_mark\t,\nlinearizer_table\tgroup_size\t3\n";

/// [`fake_classifier_grammar`] with these rows added to its tables, the
/// fake grammar's [`MINIMAL_TABLES`](crate::testing::toy_grammar::MINIMAL_TABLES).
fn fake_classifier_grammar_with_tables(
    table_rows: &[u8],
    paths: impl Fn(&dyn Fn(&str) -> Label, &[Label]) -> Vec<Path> + Send + Sync + 'static,
) -> Grammar {
    fake_grammar_with_row_paths(table_rows, paths, |marked| marked)
}

/// [`fake_classifier_grammar_with_tables`] whose rows classifier answers
/// with `row_paths` of the marked paths.
fn fake_grammar_with_row_paths(
    tables: &[u8],
    paths: impl Fn(&dyn Fn(&str) -> Label, &[Label]) -> Vec<Path> + Send + Sync + 'static,
    row_paths: fn(Vec<Path>) -> Vec<Path>,
) -> Grammar {
    let symbols = schema::symbol_table();
    let pairs: Vec<(Label, String)> = symbols
        .entries()
        .into_iter()
        .map(|(label, name)| (label as Label, name.to_string()))
        .collect();
    let marked = std::sync::Arc::new(move |input: &[Label]| {
        let label = |name: &str| {
            ROW_MARKERS
                .iter()
                .find(|(_, row)| *row == name)
                .map(|(label, _)| *label)
                .unwrap_or_else(|| symbols.label(name).unwrap() as Label)
        };
        paths(&label, input)
    });
    let rows = FakeTransducer::new()
        .with_symbols(
            pairs
                .iter()
                .cloned()
                .chain(ROW_MARKERS.map(|(label, name)| (label, name.to_string())))
                .collect(),
        )
        .with_function({
            let marked = marked.clone();
            move |input| row_paths(marked(input))
        });
    let classifier = FakeTransducer::new()
        .with_symbols(pairs.clone())
        .with_function(move |input| {
            let mut paths = marked(input);
            for path in &mut paths {
                path.arcs
                    .retain(|arc| ROW_MARKERS.iter().all(|(label, _)| *label != arc.olabel));
            }
            paths
        });
    let verbalizer = crate::Verbalizer::from_parts(
        Box::new(FakeTransducer::new().with_symbols(pairs)),
        crate::verbalizer::order::OrderTable::parse(crate::testing::toy_grammar::ORDER).unwrap(),
        std::sync::Arc::new(
            crate::LocaleTables::from_bytes(
                &[crate::testing::toy_grammar::MINIMAL_TABLES, tables].concat(),
            )
            .unwrap(),
        ),
    )
    .unwrap();
    Grammar::from_parts(
        Box::new(classifier),
        std::sync::Arc::new(verbalizer),
        crate::GrammarConfig {
            keep_paths: true,
            ..crate::GrammarConfig::new("en")
        },
    )
    .unwrap()
    .with_rows(Box::new(rows))
    .unwrap()
}

/// A row classifier whose symbols are not the classifier's, each under its
/// label, is refused: its paths would name no rows.
#[test]
fn a_row_classifier_with_other_symbols_is_refused() {
    let grammar = || fake_classifier_grammar_with_tables(GROUPED, |_, _| Vec::new());
    let mut pairs: Vec<(Label, String)> = grammar()
        .classifier_symbols()
        .entries()
        .into_iter()
        .map(|(label, name)| (label as Label, name.to_string()))
        .collect();
    let rows = |pairs: Vec<(Label, String)>| {
        Box::new(
            FakeTransducer::new()
                .with_symbols(pairs)
                .with_function(|_| Vec::new()),
        )
    };
    assert!(grammar().with_rows(rows(pairs.clone())).is_ok());
    let renumbered = pairs.last().unwrap().1.clone();
    pairs.last_mut().unwrap().0 += 1000;
    assert!(matches!(
      grammar().with_rows(rows(pairs)),
      Err(crate::Error::RowsSymbols { name }) if name == renumbered
    ));
}

/// An arc that writes `olabel` and reads nothing.
fn inserted(olabel: Label) -> Arc {
    Arc {
        ilabel: 0,
        olabel,
        weight: 0.0,
    }
}

/// The path that reads the sentence's text between its leading and
/// trailing spaces as one node, deleting the spaces inside it, as a grammar
/// that admits a run of whitespace inside a number would.
fn spanning_path(label: &dyn Fn(&str) -> Label, input: &[Label]) -> Path {
    let space = Label::from(b' ');
    let first = input.iter().position(|byte| *byte != space).unwrap_or(0);
    let last = input
        .iter()
        .rposition(|byte| *byte != space)
        .map_or(0, |at| at + 1);
    let skipped = |bytes: &[Label]| -> Vec<Arc> {
        bytes
            .iter()
            .map(|byte| Arc {
                ilabel: *byte,
                olabel: 0,
                weight: 0.0,
            })
            .collect()
    };
    let mut arcs = skipped(&input[..first]);
    arcs.extend([inserted(label("<Quantity>")), inserted(label("@integer"))]);
    arcs.extend(input[first..last].iter().map(|byte| Arc {
        ilabel: *byte,
        olabel: if *byte == space { 0 } else { *byte },
        weight: 0.0,
    }));
    arcs.push(inserted(label("</>")));
    arcs.extend(skipped(&input[last..]));
    Path { arcs, weight: 0.0 }
}

/// The path that reads each byte of the sentence as a word of its own, the
/// spaces as nothing.
fn bytewise_path(label: &dyn Fn(&str) -> Label, input: &[Label]) -> Path {
    let mut arcs = Vec::new();
    for byte in input {
        let space = *byte == Label::from(b' ');
        if !space {
            arcs.push(inserted(label("<WORD>")));
        }
        arcs.push(Arc {
            ilabel: *byte,
            olabel: if space { 0 } else { *byte },
            weight: 0.0,
        });
    }
    Path { arcs, weight: 1.0 }
}

/// The texts of `analysis`'s spans, in order.
fn span_texts(analysis: &SentenceAnalysis) -> Vec<&str> {
    analysis
        .spans
        .iter()
        .map(|span| span.range.slice(&analysis.input))
        .collect()
}

#[test]
fn an_alternative_reading_inside_a_one_best_directive_is_left_out() {
    // The one-best reads `<6>` as a directive, the alternative the `6`
    // inside it as a number.
    let grammar = fake_classifier_grammar(|label, input| {
        let copied = |bytes: &[Label]| -> Vec<Arc> {
            bytes
                .iter()
                .map(|byte| Arc {
                    ilabel: *byte,
                    olabel: *byte,
                    weight: 0.0,
                })
                .collect()
        };
        let mut directive = vec![inserted(label("<DIRECTIVE>"))];
        directive.extend(copied(input));
        let mut number = vec![inserted(label("<MARK>"))];
        number.extend(copied(&input[..1]));
        number.extend([inserted(label("<Quantity>")), inserted(label("@integer"))]);
        number.extend(copied(&input[1..2]));
        number.extend([inserted(label("</>")), inserted(label("<MARK>"))]);
        number.extend(copied(&input[2..]));
        vec![
            Path {
                arcs: directive,
                weight: 0.0,
            },
            Path {
                arcs: number,
                weight: 1.0,
            },
        ]
    });
    let analysis = classify_with(&grammar, "<6>", &Default::default()).unwrap();
    assert_eq!(
        analysis.status,
        AnalysisStatus::Ok,
        "{:?}",
        analysis.diagnostics
    );
    assert!(analysis.spans.is_empty());
    // The grammar's only directive is a pause; a pause too long to hold is
    // the writer's, read as its written word with a diagnostic.
    assert_eq!(
        directive_kind("<500>"),
        Ok(Some(DirectiveKind::Pause { milliseconds: 500 }))
    );
    assert!(directive_kind("{x}").is_err());
    let long = classify_with(&grammar, "<99999999999>", &Default::default()).unwrap();
    assert_eq!(long.status, AnalysisStatus::Ok);
    assert!(
        !long
            .tokens
            .iter()
            .any(|token| matches!(token, SentenceToken::Directive { .. }))
    );
    assert!(
        long.diagnostics.iter().any(|d| d.contains("too long")),
        "{:?}",
        long.diagnostics
    );
}

#[test]
fn a_structure_across_a_bypassed_directive_is_refused_and_the_runs_read_apart() {
    let spanning = fake_classifier_grammar(|label, input| vec![spanning_path(label, input)]);
    // Without a directive the node is one ordinary span.
    let plain = classify_with(&spanning, "5 6", &Default::default()).unwrap();
    assert_eq!(plain.status, AnalysisStatus::Ok);
    assert_eq!(span_texts(&plain), ["5 6"]);
    // The masked directive leaves spaces the node reads across: the path is
    // refused, and each run between the directives is read on its own.
    let analysis = classify_with(&spanning, "5 spell(ab) 6", &Default::default()).unwrap();
    assert_eq!(
        analysis.status,
        AnalysisStatus::Ok,
        "{:?}",
        analysis.diagnostics
    );
    assert_eq!(span_texts(&analysis), ["5", "spell(ab)", "6"]);
    assert!(
        analysis
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains("runs were read apart")),
        "{:?}",
        analysis.diagnostics
    );
    // A path that reads nothing across it is read instead, where one is
    // listed.
    let two_paths = fake_classifier_grammar(|label, input| {
        vec![spanning_path(label, input), bytewise_path(label, input)]
    });
    let analysis = classify_with(&two_paths, "5 spell(ab) 6", &Default::default()).unwrap();
    assert_eq!(
        analysis.status,
        AnalysisStatus::Ok,
        "{:?}",
        analysis.diagnostics
    );
    assert_eq!(span_texts(&analysis), ["spell(ab)"]);
    // Listing one path, the one that reads across, the runs are read on
    // their own.
    let one = crate::backend::NBestConfig {
        n: 1,
        ..Default::default()
    };
    let analysis = classify_with(&two_paths, "5 spell(ab) 6", &one).unwrap();
    assert_eq!(
        analysis.status,
        AnalysisStatus::Ok,
        "{:?}",
        analysis.diagnostics
    );
    assert_eq!(span_texts(&analysis), ["5", "spell(ab)", "6"]);
    // A node whose span splits a code point is no parse either: `é` is two
    // bytes, and a span ending after its first reads half of it.
    let map = byte_to_codepoint_map("é5");
    let mut node: quark::Node = "<Quantity> @integer 5 </>".parse().unwrap();
    node.span = Some(quark::ByteRange { start: 0, end: 3 });
    assert!(spans_read(&node, &map).is_ok());
    node.span = Some(quark::ByteRange { start: 1, end: 3 });
    assert!(spans_read(&node, &map).is_err());
}

/// `lead, 5 3`: the one-best reads a word, a mark and the interval from
/// 5 to 3 across a space; a dearer path reads one interval over all of it.
/// A rule refuses both intervals, so the region has no reading.
fn refused_interval_grammar() -> Grammar {
    fake_classifier_grammar(|label, _| {
        let names = |names: &[&str]| -> Vec<Arc> {
            names.iter().map(|name| inserted(label(name))).collect()
        };
        let read = |text: &str, copied: bool| -> Vec<Arc> {
            text.bytes()
                .map(|byte| Arc {
                    ilabel: Label::from(byte),
                    olabel: if copied { Label::from(byte) } else { 0 },
                    weight: 0.0,
                })
                .collect()
        };
        let interval = |before: &str| {
            [
                names(&["<Interval>", "@from", "<Quantity>", "@integer"]),
                read(before, false),
                read("5", true),
                names(&["</>"]),
                read(" ", false),
                names(&["@to", "<Quantity>", "@integer"]),
                read("3", true),
                names(&["</>", "</>"]),
            ]
            .concat()
        };
        let best = [
            names(&["<WORD>"]),
            read("lead", true),
            names(&["<MARK>"]),
            read(",", true),
            read(" ", false),
            interval(""),
        ]
        .concat();
        vec![
            Path {
                arcs: best,
                weight: 0.0,
            },
            Path {
                arcs: interval("lead, "),
                weight: 1.0,
            },
        ]
    })
}

/// A run no path reads is read around what no path reads in it, that kept
/// as written.
#[test]
fn a_run_no_path_reads_is_read_around_its_unread_words() {
    // The sentence's paths read across the directive; the run before it,
    // which holds `x` and no `6`, has no path.
    let grammar = fake_classifier_grammar(|label, input| {
        let holds = |byte: u8| input.contains(&Label::from(byte));
        if holds(b'x') && !holds(b'6') {
            Vec::new()
        } else {
            vec![spanning_path(label, input)]
        }
    });
    let analysis = classify_with(&grammar, "5 x spell(ab) 6", &Default::default()).unwrap();
    assert_eq!(
        analysis.status,
        AnalysisStatus::Ok,
        "{:?}",
        analysis.diagnostics
    );
    assert_eq!(span_texts(&analysis), ["5", "spell(ab)", "6"]);
    assert!(analysis.tokens.iter().any(|token| matches!(
      token,
      SentenceToken::Word { text, .. } if text == "x"
    )));
}

/// Spans put in sentence order take their links and their tokens along.
#[test]
fn spans_in_sentence_order_keep_their_links() {
    let mut later = directive_span(&crate::directive::Directive {
        range: CodepointRange::new(4, 5),
        node: quark::Node::new("Text").field("words", b"b"),
    });
    later.links = vec![SpanLink {
        kind: SpanLinkKind::GovernedBy,
        target: 1,
    }];
    let earlier = directive_span(&crate::directive::Directive {
        range: CodepointRange::new(0, 1),
        node: quark::Node::new("Text").field("words", b"a"),
    });
    let mut tokens = vec![
        SentenceToken::Span {
            range: CodepointRange::new(4, 5),
            span_index: 0,
            space_after: false,
        },
        SentenceToken::Span {
            range: CodepointRange::new(0, 1),
            span_index: 1,
            space_after: true,
        },
    ];
    let spans = in_sentence_order(vec![later, earlier], &mut tokens);
    assert_eq!(spans[0].range, CodepointRange::new(0, 1));
    assert_eq!(spans[1].links[0].target, 0);
    assert!(matches!(
        tokens[0],
        SentenceToken::Span { span_index: 1, .. }
    ));
    assert!(matches!(
        tokens[1],
        SentenceToken::Span { span_index: 0, .. }
    ));
}

/// The runs read apart keep their paths after one another: each path's rank
/// is its own, and each chosen candidate names the path of its run.
#[test]
fn the_runs_read_apart_keep_their_paths_apart() {
    let grammar = fake_classifier_grammar(|label, input| {
        vec![spanning_path(label, input), bytewise_path(label, input)]
    });
    let one = crate::backend::NBestConfig {
        n: 1,
        ..Default::default()
    };
    let (analysis, paths) = classify_timed_with_scorer(
        &grammar,
        "5 spell(ab) 6",
        &one,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert_eq!(span_texts(&analysis), ["5", "spell(ab)", "6"]);
    let mut ranks: Vec<u32> = paths.iter().map(|path| path.rank).collect();
    ranks.sort();
    ranks.dedup();
    assert_eq!(ranks.len(), paths.len(), "{ranks:?}");
    for span in &analysis.spans {
        let chosen = span.chosen().unwrap();
        if chosen.source.tier == CandidateTier::Directive {
            continue;
        }
        let path = paths
            .iter()
            .find(|path| path.rank == chosen.source.grammar_rank)
            .unwrap();
        assert!(
            path.nodes.contains(&span.range),
            "{:?} in {:?}",
            span.range,
            path.nodes
        );
    }
    let (stream, ranges) = chosen_reading(&analysis, &paths);
    assert_eq!(ranges, self::ranges(&[(0, 1), (2, 11), (12, 13)]));
    assert_eq!(stream.tokens.len(), 3, "{stream}");
}

#[test]
fn a_region_with_no_reading_keeps_its_text_as_written_tokens() {
    let grammar = refused_interval_grammar();
    let sentence = "lead, 5 3";
    let (analysis, paths) = classify_timed_with_scorer(
        &grammar,
        sentence,
        &grammar.config.n_best,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert_eq!(analysis.spans.len(), 1);
    assert_eq!(analysis.spans[0].range, CodepointRange::new(0, 9));
    assert!(analysis.spans[0].chosen().is_none());
    // The one-best's word and mark, and its interval's text split at the
    // space: never one word with a space inside, which no stream carries.
    let (stream, ranges) = chosen_reading(&analysis, &paths);
    assert_eq!(stream.to_string(), "# lead % , # 5 # 3");
    assert!(stream.to_string().parse::<quark::Stream>().is_ok());
    assert_eq!(ranges, self::ranges(&[(0, 4), (4, 5), (6, 7), (8, 9)]));
}

pub(super) fn node(text: &str) -> Node {
    from_quark(&text.parse().unwrap(), Strictness::Strict).unwrap_or_else(|e| panic!("{text}: {e}"))
}

#[test]
fn a_path_avoided_elsewhere_still_reads_its_own_region() {
    // `Mr. Don't`: the cheaper path reads `Mr` and a mark and `Don't` whole;
    // the dearer reads the abbreviation `Mr.` but cuts `Don't` at its
    // apostrophe. The cut is outside the abbreviation's region, so the dearer
    // path still offers its reading of it; the sentence keeps `Don't` whole.
    let grammar = fake_classifier_grammar(|label, _| {
        let word = |text: &str| [named(label, &["<WORD>"]), read(text, true)];
        let mark = |text: &str| [named(label, &["<MARK>"]), read(text, true)];
        let plain = [
            word("Mr").concat(),
            mark(".").concat(),
            read(" ", false),
            word("Don't").concat(),
        ]
        .concat();
        let abbreviation = [
            named(label, &["<Text>", "@written"]),
            read("Mr.", true),
            named(label, &["@expansion"]),
            written("mister"),
            named(label, &["@expansion_class"]),
            written("abbreviation"),
            named(label, &["</>"]),
            read(" ", false),
            word("Don").concat(),
            mark("'").concat(),
            word("t").concat(),
        ]
        .concat();
        vec![
            Path {
                arcs: plain,
                weight: 0.0,
            },
            Path {
                arcs: abbreviation,
                weight: 1.0,
            },
        ]
    });
    let (analysis, _) = classify_timed_with_scorer(
        &grammar,
        "Mr. Don't",
        &grammar.config.n_best,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert_eq!(analysis.spans.len(), 1, "{:?}", analysis);
    assert_eq!(analysis.spans[0].range, CodepointRange::new(0, 3));
    let renderings: Vec<String> = analysis.spans[0]
        .candidates
        .iter()
        .map(|candidate| to_quark(&candidate.node).to_string())
        .collect();
    assert!(
        renderings.iter().any(|r| r.contains("@written Mr.")),
        "{renderings:?}"
    );
    assert!(
        analysis.tokens.iter().any(|token| matches!(token,
      SentenceToken::Word { text, .. } if text == "Don't")),
        "{:?}",
        analysis.tokens
    );
    every_path_is_offered_or_refused(&grammar, "Mr. Don't");
}

#[test]
fn a_region_read_alone_keeps_its_refused_paths_together() {
    // Every path of the sentence reads `5 3` as a falling range; on its own
    // text a path also reads two counts, which the refused range's path
    // keeps in one region.
    let grammar = fake_classifier_grammar(|label, input| {
        let names = |names: &[&str]| -> Vec<Arc> {
            names.iter().map(|name| inserted(label(name))).collect()
        };
        let read = |text: &str, copied: bool| -> Vec<Arc> {
            text.bytes()
                .map(|byte| Arc {
                    ilabel: Label::from(byte),
                    olabel: if copied { Label::from(byte) } else { 0 },
                    weight: 0.0,
                })
                .collect()
        };
        let count = |digit: &str| {
            [
                names(&["<Quantity>", "@integer"]),
                read(digit, true),
                names(&["</>"]),
            ]
            .concat()
        };
        let interval = [
            names(&["<Interval>", "@from"]),
            count("5"),
            read(" ", false),
            names(&["@to"]),
            count("3"),
            names(&["</>"]),
        ]
        .concat();
        if input != b"5 3".map(Label::from) {
            let lead = [names(&["<WORD>"]), read("lead", true), read(" ", false)];
            return vec![Path {
                arcs: [lead.concat(), interval].concat(),
                weight: 0.0,
            }];
        }
        vec![
            Path {
                arcs: interval,
                weight: 0.0,
            },
            Path {
                arcs: [count("5"), read(" ", false), count("3")].concat(),
                weight: 1.0,
            },
        ]
    });
    let (analysis, _) = classify_timed_with_scorer(
        &grammar,
        "lead 5 3",
        &grammar.config.n_best,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert_eq!(analysis.spans.len(), 1);
    assert_eq!(analysis.spans[0].range, CodepointRange::new(5, 8));
    let chosen = analysis.spans[0].chosen().expect("the two counts");
    assert!(!format!("{:?}", chosen.node).contains("Interval"));
}

const COUNT_ROW: &str = "9+\tQuantity{integer}\t\t";
const MASK_ROW: &str = "(Symbol)\tText{symbol}\tmask\t";

#[test]
fn a_candidate_of_a_region_read_alone_names_its_rows() {
    // Every path of the sentence reads `5 3` as a falling range; read alone,
    // the two counts' path names the count's row once for each count.
    let grammar = fake_classifier_grammar(|label, input| {
        let count = |digit: &str| {
            [
                named(label, &["<Quantity>", "@integer"]),
                read(digit, true),
                named(label, &["</>", "#row+9+\tQuantity{integer}\t\t"]),
            ]
            .concat()
        };
        let interval = [
            named(label, &["<Interval>", "@from"]),
            count("5"),
            read(" ", false),
            named(label, &["@to"]),
            count("3"),
            named(label, &["</>"]),
        ]
        .concat();
        if input != b"5 3".map(Label::from) {
            let lead = [named(label, &["<WORD>"]), read("lead", true)].concat();
            return vec![Path {
                arcs: [lead, read(" ", false), interval].concat(),
                weight: 0.0,
            }];
        }
        vec![
            Path {
                arcs: interval,
                weight: 0.0,
            },
            Path {
                arcs: [count("5"), read(" ", false), count("3")].concat(),
                weight: 1.0,
            },
        ]
    });
    let analysis = classify(&grammar, "lead 5 3").unwrap();
    assert_eq!(analysis.spans.len(), 1);
    let chosen = analysis.spans[0].chosen().expect("the two counts");
    assert!(!format!("{:?}", chosen.node).contains("Interval"));
    assert_eq!(chosen.source.rows, Some(vec![(COUNT_ROW.to_string(), 2)]));
}

#[test]
fn a_weighed_node_names_its_row_and_rows_taken_off_cancel() {
    // `5` read as a count its row weighs; `#` as a mask whose markers add
    // the count's row and take it off again, the mask's left.
    let grammar = fake_classifier_grammar(|label, _| {
        vec![Path {
            arcs: [
                named(label, &["<Quantity>", "@integer"]),
                read("5", true),
                named(label, &["</>", "#row+9+\tQuantity{integer}\t\t"]),
                read(" ", false),
                named(label, &["<Text>", "@symbol"]),
                read("#", true),
                named(
                    label,
                    &[
                        "#row+9+\tQuantity{integer}\t\t",
                        "#row+(Symbol)\tText{symbol}\tmask\t",
                        "#row-9+\tQuantity{integer}\t\t",
                        "</>",
                    ],
                ),
            ]
            .concat(),
            weight: 0.0,
        }]
    });
    let analysis = classify(&grammar, "5 #").unwrap();
    let rows: Vec<&[(String, i32)]> = analysis
        .spans
        .iter()
        .map(|span| span.chosen().unwrap().source.rows.as_deref().unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            &[(COUNT_ROW.to_string(), 1)][..],
            &[(MASK_ROW.to_string(), 1)]
        ]
    );
}

#[test]
fn a_row_marker_never_reaches_the_structure() {
    // The same path with and without the count's marker: one analysis, one
    // kept stream, one structure, but for the candidate's rows.
    let path = |marked: bool| {
        fake_classifier_grammar(move |label, _| {
            let mut arcs = [
                named(label, &["<WORD>"]),
                read("Gate", true),
                read(" ", false),
                named(label, &["<Quantity>", "@integer"]),
                read("405", true),
                named(label, &["</>"]),
            ]
            .concat();
            if marked {
                arcs.insert(8, inserted(label("#row+9+\tQuantity{integer}\t\t")));
                arcs.push(inserted(label("#row+(Symbol)\tText{symbol}\tmask\t")));
            }
            vec![Path { arcs, weight: 0.0 }]
        })
    };
    let read = |grammar: &Grammar| {
        classify_timed_with_scorer(
            grammar,
            "Gate 405",
            &grammar.config.n_best,
            &mut Timings::default(),
            None,
        )
        .unwrap()
    };
    let (plain, plain_paths) = read(&path(false));
    let (mut marked, marked_paths) = read(&path(true));
    let rows = marked.spans[0].candidates[0]
        .source
        .rows
        .replace(Vec::new());
    assert_eq!(
        rows,
        Some(vec![(MASK_ROW.to_string(), 1), (COUNT_ROW.to_string(), 1)])
    );
    assert_eq!(marked, plain);
    assert_eq!(marked_paths, plain_paths);
    assert_eq!(
        to_quark(&marked.spans[0].candidates[0].node).to_string(),
        "<Quantity> @integer 405 </>"
    );
}

/// `5 #` read as a count and a mask, with the markers of
/// [`a_weighed_node_names_its_row_and_rows_taken_off_cancel`], by a grammar
/// whose rows classifier answers with `row_paths` of its paths: each
/// region's rows.
fn count_and_mask_rows(row_paths: fn(Vec<Path>) -> Vec<Path>) -> Vec<Option<Vec<(String, i32)>>> {
    let grammar = fake_grammar_with_row_paths(
        b"# quark TABLES v1\n",
        |label, _| {
            vec![Path {
                arcs: [
                    named(label, &["<Quantity>", "@integer"]),
                    read("5", true),
                    named(label, &["</>", "#row+9+\tQuantity{integer}\t\t"]),
                    read(" ", false),
                    named(label, &["<Text>", "@symbol"]),
                    read("#", true),
                    named(
                        label,
                        &[
                            "#row+9+\tQuantity{integer}\t\t",
                            "#row+(Symbol)\tText{symbol}\tmask\t",
                            "#row-9+\tQuantity{integer}\t\t",
                            "</>",
                        ],
                    ),
                ]
                .concat(),
                weight: 0.0,
            }]
        },
        row_paths,
    );
    classify(&grammar, "5 #")
        .unwrap()
        .spans
        .iter()
        .map(|span| span.chosen().unwrap().source.rows.clone())
        .collect()
}

/// Each path's arcs rewritten by `rewrite`, given the arcs.
fn rewritten(paths: Vec<Path>, rewrite: fn(&[Arc]) -> Vec<Arc>) -> Vec<Path> {
    paths
        .into_iter()
        .map(|path| Path {
            arcs: rewrite(&path.arcs),
            ..path
        })
        .collect()
}

#[test]
fn a_rows_classifier_that_pairs_labels_apart_names_the_same_rows() {
    let expected = vec![
        Some(vec![(COUNT_ROW.to_string(), 1)]),
        Some(vec![(MASK_ROW.to_string(), 1)]),
    ];
    assert_eq!(count_and_mask_rows(|paths| paths), expected);
    // Each arc that reads and writes split in two, the read first.
    let split = |paths| {
        rewritten(paths, |arcs| {
            arcs.iter()
                .flat_map(|arc| match (arc.ilabel, arc.olabel) {
                    (0, _) | (_, 0) => vec![*arc],
                    (ilabel, olabel) => vec![
                        Arc {
                            ilabel,
                            olabel: 0,
                            weight: arc.weight,
                        },
                        inserted(olabel),
                    ],
                })
                .collect()
        })
    };
    assert_eq!(count_and_mask_rows(split), expected);
    // Each marker reads the byte the arc after it reads, if any.
    let reading = |paths| {
        rewritten(paths, |arcs| {
            let mut arcs = arcs.to_vec();
            for index in 1..arcs.len() {
                if arcs[index - 1].ilabel == 0
                    && ROW_MARKERS
                        .iter()
                        .any(|(label, _)| *label == arcs[index - 1].olabel)
                {
                    arcs[index - 1].ilabel = std::mem::take(&mut arcs[index].ilabel);
                }
            }
            arcs
        })
    };
    assert_eq!(count_and_mask_rows(reading), expected);
}

#[test]
fn a_path_the_rows_classifier_does_not_derive_has_no_rows() {
    // The rows classifier writes the count as `6`: neither region's rows are
    // known.
    let other = |paths| {
        rewritten(paths, |arcs| {
            arcs.iter()
                .map(|arc| match arc.olabel {
                    olabel if olabel == Label::from(b'5') => Arc {
                        olabel: Label::from(b'6'),
                        ..*arc
                    },
                    _ => *arc,
                })
                .collect()
        })
    };
    assert_eq!(count_and_mask_rows(other), vec![None, None]);
}

/// Arcs that output the labels `names` names, reading nothing.
fn named(label: &dyn Fn(&str) -> Label, names: &[&str]) -> Vec<Arc> {
    names.iter().map(|name| inserted(label(name))).collect()
}

/// Arcs that read `text`, writing it when `copied`.
fn read(text: &str, copied: bool) -> Vec<Arc> {
    text.bytes()
        .map(|byte| Arc {
            ilabel: Label::from(byte),
            olabel: if copied { Label::from(byte) } else { 0 },
            weight: 0.0,
        })
        .collect()
}

/// Arcs that write `text`, reading nothing.
fn written(text: &str) -> Vec<Arc> {
    text.bytes()
        .map(|byte| inserted(Label::from(byte)))
        .collect()
}

#[test]
fn a_point_every_listed_path_reads_as_a_mark_is_searched_again_without() {
    // `M7.1`: the two cheapest paths read the point as a mark, a dearer one
    // reads it inside a code.
    let grammar = fake_classifier_grammar_with_tables(GROUPED, |label, _| {
        let marked = |words: &[&str]| {
            let mut arcs = Vec::new();
            for word in words {
                arcs.extend(named(label, &["<WORD>"]));
                arcs.extend(read(word, true));
            }
            [
                arcs,
                named(label, &["<MARK>"]),
                read(".", true),
                named(label, &["<WORD>"]),
                read("1", true),
            ]
            .concat()
        };
        let code = [
            named(label, &["<Identifier>", "@scheme"]),
            written("unknown"),
            named(label, &["@segment"]),
            read("M7.1", true),
            named(label, &["</>"]),
        ]
        .concat();
        vec![
            Path {
                arcs: marked(&["M7"]),
                weight: 0.0,
            },
            Path {
                arcs: marked(&["M", "7"]),
                weight: 1.0,
            },
            Path {
                arcs: code,
                weight: 5.0,
            },
        ]
    });
    let weights = |n: usize| -> Vec<f32> {
        let config = crate::backend::NBestConfig {
            n,
            ..Default::default()
        };
        let mut timings = Timings::default();
        let composed = compose(&*grammar.classifier, b"M7.1", &mut timings).unwrap();
        let (paths, _) = listed_alone(&grammar, composed.as_ref(), "M7.1", &config, &mut timings);
        paths.iter().map(|path| path.weight).collect()
    };
    assert_eq!(weights(2), [5.0]);
    // A listed path that reads no mark there keeps the listing.
    assert_eq!(weights(3), [0.0, 1.0, 5.0]);
    every_path_is_offered_or_refused(&grammar, "M7.1");
}

/// The paths of a grammar that reads `pieces`, each a list of a path's
/// pieces: `.` as a mark, a piece that holds a point beside letters as a
/// name, any other as a word. The weights count up from nought. Returns what
/// each path kept of `pieces`' text is refused for, at the n best `n`.
fn kept_of_pieces(
    pieces: &'static [&'static [&'static str]],
    n: usize,
) -> Vec<(f64, Option<Refusal>)> {
    let grammar = fake_classifier_grammar_with_tables(GROUPED, move |label, _| {
        let piece = |text: &&str| match *text {
            "." => [named(label, &["<MARK>"]), read(".", true)].concat(),
            name if name.contains('.') => [
                named(label, &["<Identifier>", "@scheme"]),
                written("unknown"),
                named(label, &["@separator"]),
                written("none"),
                named(label, &["@segment"]),
                read(name, true),
                named(label, &["</>"]),
            ]
            .concat(),
            word => [named(label, &["<WORD>"]), read(word, true)].concat(),
        };
        let path = |pieces: &&[&str]| pieces.iter().flat_map(piece).collect();
        pieces
            .iter()
            .map(path)
            .zip(0u8..)
            .map(|(arcs, weight)| Path {
                arcs,
                weight: f32::from(weight),
            })
            .collect()
    });
    let text = pieces[0].concat();
    let config = crate::backend::NBestConfig {
        n,
        ..Default::default()
    };
    let (_, kept) =
        classify_timed_with_scorer(&grammar, &text, &config, &mut Timings::default(), None)
            .unwrap();
    every_path_is_offered_or_refused(&grammar, &text);
    kept.iter()
        .map(|path| (path.weight, path.refused))
        .collect()
}

#[test]
fn a_path_that_cuts_a_word_another_reads_whole_is_refused() {
    // `list.length` read `li` and the abbreviation `st.`, `mary.tsui` read
    // `mary.ts` and `ui`: either cuts a word the other path reads whole,
    // whichever is cheaper, whether the first search lists both (n = 2) or
    // the search without the point's mark finds the cut one (n = 1). A letter
    // outside ASCII and a combining mark are letters of the word.
    let cut = Some(Refusal::WordCut);
    let dearer: [&[&[&str]]; 3] = [
        &[&["list", ".", "length"], &["li", "st.", "length"]],
        &[&["für", ".", "rich"], &["f", "ür.", "rich"]],
        &[&["fu\u{308}r", ".", "rich"], &["fu", "\u{308}r.", "rich"]],
    ];
    for pieces in dearer {
        assert_eq!(kept_of_pieces(pieces, 1), [(0.0, None)], "{pieces:?}");
        let kept = kept_of_pieces(pieces, 2);
        assert_eq!(kept, [(0.0, None), (1.0, cut)], "{pieces:?}");
    }
    let kept = kept_of_pieces(&[&["mary.ts", "ui"], &["mary", ".", "tsui"]], 2);
    assert_eq!(kept, [(0.0, cut), (1.0, None)]);
    // With no other reading of the word, the path that cuts it stays.
    assert_eq!(kept_of_pieces(&[&["mary.ts", "ui"]], 1), [(0.0, None)]);
}

#[test]
fn a_name_read_whole_takes_the_place_of_its_words() {
    // `sns.php`: the name read whole, not `sns.ph` and `p`, which is cheaper
    // and reads no point as a mark either. The first search lists them all
    // (n = 3), or the search without the point's mark finds the two (n = 2).
    let pieces: &[&[&str]] = &[&["sns", ".", "php"], &["sns.ph", "p"], &["sns.php"]];
    let cut = Some(Refusal::WordCut);
    let kept = kept_of_pieces(pieces, 3);
    assert_eq!(
        kept,
        [(0.0, Some(Refusal::GluedMark)), (1.0, cut), (2.0, None)]
    );
    assert_eq!(kept_of_pieces(pieces, 2), [(2.0, None), (1.0, cut)]);
}

#[test]
fn a_word_is_a_run_of_letters_parted_as_an_identifier_s() {
    for (text, expected) in [
        ("list.length", vec!["list", "length"]),
        ("i@m\u{fc}nchen.de", vec!["m\u{fc}nchen", "de"]),
        ("mu\u{308}nchen", vec!["mu\u{308}nchen"]),
        ("2 server.go x2request", vec!["server", "go", "request"]),
        // The words of an identifier, by its capitals.
        (
            "x.JPTokyo listAppend",
            vec!["JP", "Tokyo", "list", "Append"],
        ),
        // A symbol beside a letter of another script.
        (
            "\u{394}T \u{3bc}L \u{3bb}\u{3cc}\u{3b3}",
            vec!["\u{3bb}\u{3cc}\u{3b3}"],
        ),
        // A script written without spaces writes none.
        ("\u{30b5}\u{30a4}\u{30ba}km", vec!["km"]),
    ] {
        let chars: Vec<char> = text.chars().collect();
        let found: Vec<String> = words(&chars)
            .iter()
            .map(|word| chars[word.start..word.end].iter().collect())
            .collect();
        assert_eq!(found, expected, "{text}");
    }
    // A path may end a piece where two of them meet, and nowhere else.
    let kept = kept_of_pieces(&[&["x.J", "PTokyo"], &["x.JP", "Tokyo"]], 2);
    assert_eq!(kept, [(0.0, Some(Refusal::WordCut)), (1.0, None)]);
}

#[test]
fn a_structure_that_takes_a_number_s_unit_may_end_inside_letters() {
    // `10kmx`: the amount ends at its unit, the code `10km` is no amount.
    for (amount, refused) in [(true, None), (false, Some(Refusal::WordCut))] {
        let grammar = fake_classifier_grammar_with_tables(GROUPED, move |label, _| {
            let read_as = if amount {
                [
                    named(label, &["<Quantity>", "@integer"]),
                    read("10", true),
                    named(label, &["@unit"]),
                    written("kilometer"),
                    named(label, &["@unit_written"]),
                    read("km", true),
                    named(label, &["</>"]),
                ]
            } else {
                [
                    named(label, &["<Identifier>", "@scheme"]),
                    written("unknown"),
                    named(label, &["@separator"]),
                    written("none"),
                    named(label, &["@segment"]),
                    read("10km", true),
                    named(label, &["</>"]),
                ]
            };
            let word = |text| [named(label, &["<WORD>"]), read(text, true)].concat();
            vec![
                Path {
                    arcs: [read_as.concat(), word("x")].concat(),
                    weight: 0.0,
                },
                Path {
                    arcs: word("10kmx"),
                    weight: 1.0,
                },
            ]
        });
        let (_, kept) = classify_timed_with_scorer(
            &grammar,
            "10kmx",
            &grammar.config.n_best,
            &mut Timings::default(),
            None,
        )
        .unwrap();
        assert_eq!(kept[0].refused, refused, "amount {amount}: {kept:?}");
    }
}

#[test]
fn a_code_s_hyphen_is_no_sign_of_its_number() {
    // `GPT-3.5`: the two cheapest paths read the hyphen as the number's sign
    // and the point as a mark after the code `GPT-3`. Without either, the
    // hyphen joins the name to its number. After a word of a script written
    // without spaces (ja `気温は-3.5`) and without the table's row the sign
    // stands.
    let best = |rows: &'static [u8], name: &'static str| {
        let grammar = fake_classifier_grammar_with_tables(rows, move |label, _| {
            let word = [named(label, &["<WORD>"]), read(name, true)].concat();
            let number = |sign: bool| {
                let sign = if sign {
                    [
                        named(label, &["@sign"]),
                        written("negative"),
                        read("-", false),
                    ]
                    .concat()
                } else {
                    Vec::new()
                };
                [
                    named(label, &["<Quantity>"]),
                    sign,
                    named(label, &["@integer"]),
                    read("3", true),
                    named(label, &["@decimal_tail"]),
                    read(".", false),
                    read("5", true),
                    named(label, &["</>"]),
                ]
                .concat()
            };
            let mark = |text| [named(label, &["<MARK>"]), read(text, true)].concat();
            let five = [named(label, &["<WORD>"]), read("5", true)].concat();
            let code = [
                named(label, &["<Identifier>", "@scheme"]),
                written("unknown"),
                named(label, &["@separator"]),
                written("none"),
                named(label, &["@segment"]),
                read(name, true),
                read("-3", true),
                named(label, &["</>"]),
            ]
            .concat();
            vec![
                Path {
                    arcs: [word.clone(), number(true)].concat(),
                    weight: 0.0,
                },
                Path {
                    arcs: [code, mark("."), five].concat(),
                    weight: 1.0,
                },
                Path {
                    arcs: [word, mark("-"), number(false)].concat(),
                    weight: 2.0,
                },
            ]
        });
        let config = crate::backend::NBestConfig {
            n: 2,
            ..Default::default()
        };
        let (_, kept) = classify_timed_with_scorer(
            &grammar,
            &format!("{name}-3.5"),
            &config,
            &mut Timings::default(),
            None,
        )
        .unwrap();
        let kept = kept.iter().find(|path| path.refused.is_none());
        kept.map(|path| path.weight)
    };
    const ROWS: &[u8] = b"linearizer_table\tcompound_hyphen\t-\n";
    assert_eq!(best(ROWS, "GPT"), Some(2.0));
    assert_eq!(best(ROWS, "気温は"), Some(0.0));
    assert_eq!(best(GROUPED, "GPT"), Some(0.0));
}

#[test]
fn the_wider_search_without_glued_points_keeps_what_the_first_listing_said() {
    // `M-7.1`: the one path listed reads the point as a mark after the code
    // `M-7`. Without the point, the cheapest path is refused (a street
    // outside an address) and the next reads the code's hyphen as a mark,
    // leaving unsaid what the code said, so the wider search lists it no
    // more than the first did.
    let grammar = fake_classifier_grammar_with_tables(GROUPED, |label, _| {
        let code = |text: &str| {
            [
                named(label, &["<Identifier>", "@scheme"]),
                written("unknown"),
                named(label, &["@segment"]),
                read(text, true),
                named(label, &["</>"]),
            ]
            .concat()
        };
        let listed = [
            code("M-7"),
            named(label, &["<MARK>"]),
            read(".", true),
            named(label, &["<WORD>"]),
            read("1", true),
        ]
        .concat();
        let street = [
            named(label, &["<Street>", "@name", "<Text>", "@words"]),
            read("M-7.1", true),
            named(label, &["</>", "</>"]),
        ]
        .concat();
        let unsaid = [
            named(label, &["<WORD>"]),
            read("M", true),
            named(label, &["<MARK>"]),
            read("-", true),
            named(label, &["<Quantity>", "@integer"]),
            read("7", true),
            named(label, &["@decimal_tail"]),
            read(".", false),
            read("1", true),
            named(label, &["</>"]),
        ]
        .concat();
        [listed, street, unsaid, code("M-7.1")]
            .into_iter()
            .zip([0.0, 1.0, 2.0, 3.0])
            .map(|(arcs, weight)| Path { arcs, weight })
            .collect()
    });
    let config = crate::backend::NBestConfig {
        n: 1,
        ..Default::default()
    };
    let (_, kept) =
        classify_timed_with_scorer(&grammar, "M-7.1", &config, &mut Timings::default(), None)
            .unwrap();
    let kept: Vec<(f64, Option<Refusal>)> = kept
        .iter()
        .map(|path| (path.weight, path.refused))
        .collect();
    assert!(!kept.contains(&(2.0, None)), "{kept:?}");
}

#[test]
fn a_path_that_leaves_a_mark_unsaid_still_offers_its_other_regions() {
    // `#7.1 25`: both paths listed first read the point as a mark, the
    // cheapest after the code `#7`. Without the point, the cheapest path
    // reads the code's number sign as a mark, leaving unsaid what the code
    // said: it is no path of the sentence and offers `#7.1` nothing
    // (`Refusal::UnsaidMark`), but its `25` read as a code is a reading of
    // that region. The next reads `#7.1` whole and heads the sentence.
    let grammar = fake_classifier_grammar_with_tables(GROUPED, |label, _| {
        let identifier = |text: &str| {
            [
                named(label, &["<Identifier>", "@scheme"]),
                written("unknown"),
                named(label, &["@separator"]),
                written("none"),
                named(label, &["@segment"]),
                read(text, true),
                named(label, &["</>"]),
            ]
            .concat()
        };
        let count = [
            named(label, &["<Quantity>", "@integer"]),
            read("25", true),
            named(label, &["</>"]),
        ]
        .concat();
        let listed = [
            identifier("#7"),
            named(label, &["<MARK>"]),
            read(".", true),
            named(label, &["<WORD>"]),
            read("1", true),
            read(" ", false),
            count.clone(),
        ]
        .concat();
        let unsaid = [
            named(label, &["<MARK>"]),
            read("#", true),
            named(label, &["<Quantity>", "@integer"]),
            read("7", true),
            named(label, &["@decimal_tail"]),
            read(".", false),
            read("1", true),
            named(label, &["</>"]),
            read(" ", false),
            identifier("25"),
        ]
        .concat();
        let codes = [
            identifier("#7"),
            named(label, &["<MARK>"]),
            read(".", true),
            identifier("1"),
            read(" ", false),
            count.clone(),
        ]
        .concat();
        let whole = [identifier("#7.1"), read(" ", false), count].concat();
        [listed, codes, unsaid, whole]
            .into_iter()
            .zip([0.0, 0.5, 1.0, 2.0])
            .map(|(arcs, weight)| Path { arcs, weight })
            .collect()
    });
    let mut config = grammar.config.n_best;
    config.n = 2;
    let (analysis, kept) =
        classify_timed_with_scorer(&grammar, "#7.1 25", &config, &mut Timings::default(), None)
            .unwrap();
    let refused: Vec<(f64, Option<Refusal>)> = kept
        .iter()
        .map(|path| (path.weight, path.refused))
        .collect();
    assert!(
        refused.contains(&(1.0, Some(Refusal::UnsaidMark))),
        "{refused:?}"
    );
    let offered = |range: CodepointRange| -> Vec<String> {
        let span = analysis
            .spans
            .iter()
            .find(|span| span.range == range)
            .unwrap_or_else(|| panic!("no region {range:?}: {analysis:?}"));
        span.candidates
            .iter()
            .map(|candidate| night_heron_structure::marshal::to_quark(&candidate.node).to_string())
            .collect()
    };
    let code = offered(CodepointRange::new(0, 4));
    assert!(
        code.iter().all(|reading| !reading.contains("Quantity")),
        "{code:?}"
    );
    let number = offered(CodepointRange::new(5, 7));
    assert!(
        number.iter().any(|reading| reading.contains("Identifier")),
        "{number:?}"
    );
    assert!(
        number.iter().any(|reading| reading.contains("Quantity")),
        "{number:?}"
    );
    every_path_is_offered_or_refused(&grammar, "#7.1 25");
}

#[test]
fn a_path_that_leaves_a_mark_unsaid_widens_no_region() {
    // `#7.1 25`: as in the test above, but the path that leaves the number
    // sign a mark reads `7.1 25` as one node, an interval. Only the
    // sentence's paths form regions, so `#7.1` and `25` stay two.
    let grammar = fake_classifier_grammar_with_tables(GROUPED, |label, _| {
        let identifier = |text: &str| {
            [
                named(label, &["<Identifier>", "@scheme"]),
                written("unknown"),
                named(label, &["@separator"]),
                written("none"),
                named(label, &["@segment"]),
                read(text, true),
                named(label, &["</>"]),
            ]
            .concat()
        };
        let count = [
            named(label, &["<Quantity>", "@integer"]),
            read("25", true),
            named(label, &["</>"]),
        ]
        .concat();
        let pointed = |last: Vec<Arc>| {
            [
                identifier("#7"),
                named(label, &["<MARK>"]),
                read(".", true),
                last,
                read(" ", false),
                count.clone(),
            ]
            .concat()
        };
        let unsaid = [
            named(label, &["<MARK>"]),
            read("#", true),
            named(label, &["<Interval>", "@from", "<Quantity>", "@integer"]),
            read("7", true),
            named(label, &["@decimal_tail"]),
            read(".", false),
            read("1", true),
            named(label, &["</>"]),
            read(" ", false),
            named(label, &["@to", "<Quantity>", "@integer"]),
            read("25", true),
            named(label, &["</>", "</>"]),
        ]
        .concat();
        let whole = [identifier("#7.1"), read(" ", false), count.clone()].concat();
        [
            pointed([named(label, &["<WORD>"]), read("1", true)].concat()),
            pointed(identifier("1")),
            unsaid,
            whole,
        ]
        .into_iter()
        .zip([0.0, 0.5, 1.0, 2.0])
        .map(|(arcs, weight)| Path { arcs, weight })
        .collect()
    });
    let mut config = grammar.config.n_best;
    config.n = 2;
    let (analysis, kept) =
        classify_timed_with_scorer(&grammar, "#7.1 25", &config, &mut Timings::default(), None)
            .unwrap();
    let refused: Vec<(f64, Option<Refusal>)> = kept
        .iter()
        .map(|path| (path.weight, path.refused))
        .collect();
    assert!(
        refused.contains(&(1.0, Some(Refusal::UnsaidMark))),
        "{refused:?}"
    );
    let regions: Vec<CodepointRange> = analysis.spans.iter().map(|span| span.range).collect();
    assert_eq!(
        regions,
        [CodepointRange::new(0, 4), CodepointRange::new(5, 7)],
        "{analysis:?}"
    );
}

/// The grammar of `7-1.5 9-3`, its paths in this order: both paths listed
/// first read the point as a mark after the code `7-1`; `moved` reads the
/// hyphen as a mark before a decimal `1.5`, leaving it unsaid, and
/// `9-3` as a falling interval, which the structural rules refuse; `whole`
/// reads `7-1.5` whole and, with `falling`, `9-3` as that interval too.
fn moved_and_falling_grammar(falling_whole: bool, order: [usize; 2]) -> Grammar {
    fake_classifier_grammar_with_tables(
        b"# quark TABLES v1\nlinearizer_table\tgroup_mark\t,\n\
      linearizer_table\tgroup_size\t3\nlinearizer_table\tpause_mark\t-\n\
      mark_sound_table\t-\t,\n",
        move |label, _| {
            let count = |digits: &str| {
                [
                    named(label, &["<Quantity>", "@integer"]),
                    read(digits, true),
                    named(label, &["</>"]),
                ]
                .concat()
            };
            let identifier = |text: &str| {
                [
                    named(label, &["<Identifier>", "@scheme"]),
                    written("unknown"),
                    named(label, &["@separator"]),
                    written("none"),
                    named(label, &["@segment"]),
                    read(text, true),
                    named(label, &["</>"]),
                ]
                .concat()
            };
            let falling = [
                read(" ", false),
                named(label, &["<Interval>", "@from"]),
                count("9"),
                read("-", false),
                named(label, &["@to"]),
                count("3"),
                named(label, &["</>"]),
            ]
            .concat();
            let code = [read(" ", false), identifier("9-3")].concat();
            let pointed = |last: Vec<Arc>| {
                [
                    identifier("7-1"),
                    named(label, &["<MARK>"]),
                    read(".", true),
                    last,
                    code.clone(),
                ]
                .concat()
            };
            let moved = [
                count("7"),
                named(label, &["<MARK>"]),
                read("-", true),
                named(label, &["<Quantity>", "@integer"]),
                read("1", true),
                named(label, &["@decimal_tail"]),
                read(".", false),
                read("5", true),
                named(label, &["</>"]),
                falling.clone(),
            ]
            .concat();
            let whole = [
                identifier("7-1.5"),
                if falling_whole { falling } else { code.clone() },
            ]
            .concat();
            let mut cut = [moved, whole];
            if order == [1, 0] {
                cut.swap(0, 1);
            }
            [
                pointed([named(label, &["<WORD>"]), read("5", true)].concat()),
                pointed(identifier("5")),
            ]
            .into_iter()
            .chain(cut)
            .zip([0.0, 0.5, 1.0, 2.0])
            .map(|(arcs, weight)| Path { arcs, weight })
            .collect()
        },
    )
}

#[test]
fn a_path_that_leaves_a_mark_unsaid_is_dropped_as_a_sentence_path_is() {
    // `whole` reads no refused structure, so the moved path, which reads the
    // falling interval, is dropped (`drop_refused`): its interval is never
    // offered, nor reported as the grammar's defect.
    let grammar = moved_and_falling_grammar(false, [0, 1]);
    let mut config = grammar.config.n_best;
    config.n = 2;
    let (analysis, _) = classify_timed_with_scorer(
        &grammar,
        "7-1.5 9-3",
        &config,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    let defects: Vec<&SpanDiagnostic> = analysis
        .spans
        .iter()
        .flat_map(|span| &span.diagnostics)
        .filter(|diagnostic| matches!(diagnostic, SpanDiagnostic::InvalidCandidate { .. }))
        .collect();
    assert!(defects.is_empty(), "{defects:?}");
}

#[test]
fn a_path_that_leaves_a_mark_unsaid_is_cut_past_the_n_best() {
    // Every path reads the falling interval: the glued search lists `whole`
    // alone (n = 1), drops it and searches wider; `whole` keeps its place
    // and the moved path, listed after it, is past the n best, so its decimal
    // reading of `7-1.5` is not offered.
    let grammar = moved_and_falling_grammar(true, [1, 0]);
    let mut config = grammar.config.n_best;
    config.n = 1;
    let (analysis, _) = classify_timed_with_scorer(
        &grammar,
        "7-1.5 9-3",
        &config,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    let readings: Vec<String> = analysis
        .spans
        .iter()
        .flat_map(|span| &span.candidates)
        .map(|candidate| night_heron_structure::marshal::to_quark(&candidate.node).to_string())
        .collect();
    assert!(
        readings
            .iter()
            .all(|reading| !reading.contains("decimal_tail")),
        "{readings:?}"
    );
}

#[test]
fn a_mark_read_inside_the_listed_code_is_left_unsaid_whatever_it_sounds() {
    // `7-1.5` and `7/1.5`: both paths listed first read the point as a mark
    // after the code `7-1`. Without the point, the cheapest path reads the
    // code's middle mark as a mark before a decimal `1.5`, which leaves it
    // unsaid, the hyphen said as the pause as the slash said "slash": with a
    // dearer path that reads `7-1.5` whole, the search without the point is
    // kept and the decimal path refused (`Refusal::UnsaidMark`); without one,
    // that search is not kept and the first listing stands.
    let cases = ["-", "/"]
        .into_iter()
        .flat_map(|mark| [(mark, true), (mark, false)]);
    for (mark, read_whole) in cases {
        let text = format!("7{mark}1.5");
        let code = format!("7{mark}1");
        let whole = text.clone();
        let grammar = fake_classifier_grammar_with_tables(
            b"# quark TABLES v1\nlinearizer_table\tgroup_mark\t,\n\
        linearizer_table\tgroup_size\t3\n\
        linearizer_table\tpause_mark\t-\nmark_sound_table\t-\t,\n\
        mark_sound_table\t/\tslash\n",
            move |label, _| {
                let identifier = |text: &str| {
                    [
                        named(label, &["<Identifier>", "@scheme"]),
                        written("unknown"),
                        named(label, &["@separator"]),
                        written("none"),
                        named(label, &["@segment"]),
                        read(text, true),
                        named(label, &["</>"]),
                    ]
                    .concat()
                };
                let pointed = |last: Vec<Arc>| {
                    [
                        identifier(&code),
                        named(label, &["<MARK>"]),
                        read(".", true),
                        last,
                    ]
                    .concat()
                };
                let decimal = [
                    named(label, &["<Quantity>", "@integer"]),
                    read("7", true),
                    named(label, &["</>", "<MARK>"]),
                    read(mark, true),
                    named(label, &["<Quantity>", "@integer"]),
                    read("1", true),
                    named(label, &["@decimal_tail"]),
                    read(".", false),
                    read("5", true),
                    named(label, &["</>"]),
                ]
                .concat();
                [
                    pointed([named(label, &["<WORD>"]), read("5", true)].concat()),
                    pointed(identifier("5")),
                    decimal,
                    identifier(&whole),
                ]
                .into_iter()
                .take(if read_whole { 4 } else { 3 })
                .zip([0.0, 0.5, 1.0, 2.0])
                .map(|(arcs, weight)| Path { arcs, weight })
                .collect()
            },
        );
        let mut config = grammar.config.n_best;
        config.n = 2;
        let (analysis, _) =
            classify_timed_with_scorer(&grammar, &text, &config, &mut Timings::default(), None)
                .unwrap();
        let readings: Vec<String> = analysis
            .spans
            .iter()
            .flat_map(|span| &span.candidates)
            .map(|candidate| night_heron_structure::marshal::to_quark(&candidate.node).to_string())
            .collect();
        let decimal = readings
            .iter()
            .any(|reading| reading.contains("decimal_tail"));
        assert!(!decimal, "{mark} {read_whole}: {readings:?}");
    }
}

#[test]
fn a_point_every_kept_path_reads_as_a_mark_is_searched_again_without() {
    // `5-3.1` (`10-2.5 mg`): the cheapest path reads the point inside a
    // falling interval, which the rules refuse; the two next, all the wider
    // search keeps, read it as a mark, and a dearer one reads it inside a
    // count.
    let grammar = fake_classifier_grammar_with_tables(GROUPED, |label, _| {
        let count = |digits: &str| {
            [
                named(label, &["<Quantity>", "@integer"]),
                read(digits, true),
                named(label, &["</>"]),
            ]
            .concat()
        };
        let decimal = [
            named(label, &["<Quantity>", "@integer"]),
            read("3", true),
            named(label, &["@decimal_tail"]),
            read(".", false),
            read("1", true),
            named(label, &["</>"]),
        ]
        .concat();
        let mark = |text: &str| [named(label, &["<MARK>"]), read(text, true)].concat();
        let falling = [
            named(label, &["<Interval>", "@from"]),
            count("5"),
            read("-", false),
            named(label, &["@to"]),
            decimal.clone(),
            named(label, &["</>"]),
        ]
        .concat();
        let marked = [count("5"), mark("-"), count("3"), mark("."), count("1")].concat();
        let worded = [
            named(label, &["<WORD>"]),
            read("5-3", true),
            mark("."),
            count("1"),
        ]
        .concat();
        let counted = [count("5"), mark("-"), decimal].concat();
        [falling, marked, worded, counted]
            .into_iter()
            .zip([0.0, 1.0, 2.0, 5.0])
            .map(|(arcs, weight)| Path { arcs, weight })
            .collect()
    });
    let config = crate::backend::NBestConfig {
        n: 2,
        ..Default::default()
    };
    let (_, kept) =
        classify_timed_with_scorer(&grammar, "5-3.1", &config, &mut Timings::default(), None)
            .unwrap();
    let kept: Vec<(f64, Option<Refusal>)> = kept
        .iter()
        .map(|path| (path.weight, path.refused))
        .collect();
    assert!(kept.contains(&(5.0, None)), "{kept:?}");
    assert!(!kept.contains(&(1.0, None)), "{kept:?}");
    assert!(!kept.contains(&(2.0, None)), "{kept:?}");
    every_path_is_offered_or_refused(&grammar, "5-3.1");
}

#[test]
fn a_path_reading_a_refused_glued_symbol_keeps_no_point_from_the_search_without() {
    // `5-3.1` (`80/12.5 mg`): the wider search keeps a path reading the
    // point as a mark and one reading the hyphen between the digits as a word
    // of its own, which the shape rules refuse; the second keeps no point, so
    // the sentence is read again without the point's mark.
    let grammar = fake_classifier_grammar_with_tables(
    b"linearizer_table\tbetween_digit_marks\t-\nlinearizer_table\tgroup_mark\t,\nlinearizer_table\tgroup_size\t3\n",
    |label, _| {
      let count = |digits: &str| {
        [
          named(label, &["<Quantity>", "@integer"]),
          read(digits, true),
          named(label, &["</>"]),
        ]
        .concat()
      };
      let decimal = [
        named(label, &["<Quantity>", "@integer"]),
        read("3", true),
        named(label, &["@decimal_tail"]),
        read(".", false),
        read("1", true),
        named(label, &["</>"]),
      ]
      .concat();
      let mark =
        |text: &str| [named(label, &["<MARK>"]), read(text, true)].concat();
      let falling = [
        named(label, &["<Interval>", "@from"]),
        count("5"),
        read("-", false),
        named(label, &["@to"]),
        decimal.clone(),
        named(label, &["</>"]),
      ]
      .concat();
      let marked =
        [count("5"), mark("-"), count("3"), mark("."), count("1")].concat();
      let signed = [
        count("5"),
        named(label, &["<Text>", "@symbol"]),
        read("-", true),
        named(label, &["@reading"]),
        written("to"),
        named(label, &["</>"]),
        decimal.clone(),
      ]
      .concat();
      let counted = [count("5"), mark("-"), decimal].concat();
      [falling, marked, signed, counted]
        .into_iter()
        .zip([0.0, 1.0, 1.5, 5.0])
        .map(|(arcs, weight)| Path { arcs, weight })
        .collect()
    },
  );
    let config = crate::backend::NBestConfig {
        n: 2,
        ..Default::default()
    };
    let (_, kept) =
        classify_timed_with_scorer(&grammar, "5-3.1", &config, &mut Timings::default(), None)
            .unwrap();
    let kept: Vec<(f64, Option<Refusal>)> = kept
        .iter()
        .map(|path| (path.weight, path.refused))
        .collect();
    assert!(kept.contains(&(5.0, None)), "{kept:?}");
    assert!(!kept.contains(&(1.0, None)), "{kept:?}");
}

#[test]
fn where_every_path_reads_a_refused_glued_symbol_each_still_keeps_its_point() {
    // `5-3.1` (`81-572.1/573.1`): the one path listed reads the hyphen as a
    // word of its own and the point as a mark; no path reads neither, so the
    // sentence is still read again without the point's mark.
    let grammar = fake_classifier_grammar_with_tables(
    b"linearizer_table\tbetween_digit_marks\t-\nlinearizer_table\tgroup_mark\t,\nlinearizer_table\tgroup_size\t3\n",
    |label, _| {
      let count = |digits: &str| {
        [
          named(label, &["<Quantity>", "@integer"]),
          read(digits, true),
          named(label, &["</>"]),
        ]
        .concat()
      };
      let symbol = [
        named(label, &["<Text>", "@symbol"]),
        read("-", true),
        named(label, &["@reading"]),
        written("to"),
        named(label, &["</>"]),
      ]
      .concat();
      let decimal = [
        named(label, &["<Quantity>", "@integer"]),
        read("3", true),
        named(label, &["@decimal_tail"]),
        read(".", false),
        read("1", true),
        named(label, &["</>"]),
      ]
      .concat();
      let marked = [
        count("5"),
        symbol.clone(),
        count("3"),
        named(label, &["<MARK>"]),
        read(".", true),
        count("1"),
      ]
      .concat();
      let signed = [count("5"), symbol, decimal].concat();
      vec![
        Path {
          arcs: marked,
          weight: 0.0,
        },
        Path {
          arcs: signed,
          weight: 1.0,
        },
      ]
    },
  );
    let config = crate::backend::NBestConfig {
        n: 1,
        ..Default::default()
    };
    let (_, kept) =
        classify_timed_with_scorer(&grammar, "5-3.1", &config, &mut Timings::default(), None)
            .unwrap();
    assert!(kept.iter().any(|path| path.weight == 1.0), "{kept:?}");
}

#[test]
fn a_symbol_glued_between_a_code_s_letters_and_its_number_is_no_word_of_its_own() {
    // `FW-1.2.3`, `DRV-3.0.2`, `FW-4.1.7`, `LB-22.918`: the hyphen, a compound
    // mark, read as "minus" is refused, the hyphen joining the code stays.
    for (letters, number) in [
        ("FW", "1.2.3"),
        ("DRV", "3.0.2"),
        ("FW", "4.1.7"),
        ("LB", "22.918"),
    ] {
        let text = format!("{letters}-{number}");
        let grammar = fake_classifier_grammar_with_tables(
            b"linearizer_table\tcompound_hyphen\t-\n",
            move |label, _| {
                let spelled = [
                    named(label, &["<Text>", "@spelled"]),
                    read(letters, true),
                    named(label, &["</>"]),
                ]
                .concat();
                let code = [
                    named(label, &["<Identifier>", "@scheme"]),
                    written("unknown"),
                    named(label, &["@separator"]),
                    written("none"),
                    named(label, &["@segment"]),
                    read(number, true),
                    named(label, &["</>"]),
                ]
                .concat();
                let minus = [
                    named(label, &["<Text>", "@symbol"]),
                    read("-", true),
                    named(label, &["@reading"]),
                    written("minus"),
                    named(label, &["</>"]),
                ]
                .concat();
                let joined = [named(label, &["<MARK>"]), read("-", true)].concat();
                vec![
                    Path {
                        arcs: [spelled.clone(), minus, code.clone()].concat(),
                        weight: 0.0,
                    },
                    Path {
                        arcs: [spelled, joined, code].concat(),
                        weight: 1.0,
                    },
                ]
            },
        );
        let (_, kept) = classify_timed_with_scorer(
            &grammar,
            &text,
            &grammar.config.n_best,
            &mut Timings::default(),
            None,
        )
        .unwrap();
        let kept: Vec<(f64, Option<Refusal>)> = kept
            .iter()
            .map(|path| (path.weight, path.refused))
            .collect();
        assert!(
            kept.contains(&(0.0, Some(Refusal::GluedMark))),
            "{text}: {kept:?}"
        );
        assert!(kept.contains(&(1.0, None)), "{text}: {kept:?}");
    }
}

#[test]
fn the_one_best_listed_again_takes_its_place() {
    // `12`: the n-best search lists the one-best again, led by an
    // epsilon arc, before a dearer code.
    let grammar = fake_classifier_grammar(|label, _| {
        let count = [
            named(label, &["<Quantity>", "@integer"]),
            read("12", true),
            named(label, &["</>"]),
        ]
        .concat();
        let code = [
            named(label, &["<Identifier>", "@scheme"]),
            written("unknown"),
            named(label, &["@separator"]),
            written("none"),
            named(label, &["@segment"]),
            read("12", true),
            named(label, &["</>"]),
        ]
        .concat();
        vec![
            Path {
                arcs: count.clone(),
                weight: 0.0,
            },
            Path {
                arcs: [vec![inserted(0)], count].concat(),
                weight: 0.0,
            },
            Path {
                arcs: code,
                weight: 2.0,
            },
        ]
    });
    let mut timings = Timings::default();
    let composed = compose(&*grammar.classifier, b"12", &mut timings).unwrap();
    let config = crate::backend::NBestConfig::default();
    let (paths, _) = listed_alone(&grammar, composed.as_ref(), "12", &config, &mut timings);
    let weights: Vec<f32> = paths.iter().map(|path| path.weight).collect();
    assert_eq!(weights, [0.0, 0.0, 2.0]);
    // The code keeps its rank after the one-best listed twice, which gives
    // no second candidate.
    let analysis = classify(&grammar, "12").unwrap();
    let ranks: Vec<u32> = analysis.spans[0]
        .candidates
        .iter()
        .map(|candidate| candidate.source.grammar_rank)
        .collect();
    assert_eq!(ranks, [0, 2]);
}

/// `5 3`: a falling interval, the same interval in other arcs, then two
/// counts or, without `counts`, the interval in still other arcs.
fn falling_grammar(counts: bool) -> Grammar {
    falling_grammar_with_row_paths(counts, |marked| marked)
}

/// [`falling_grammar`] whose rows classifier answers with `row_paths` of
/// its paths.
fn falling_grammar_with_row_paths(counts: bool, row_paths: fn(Vec<Path>) -> Vec<Path>) -> Grammar {
    let paths = move |label: &dyn Fn(&str) -> Label, _: &[Label]| {
        let count = |digit: &str| {
            [
                named(label, &["<Quantity>", "@integer"]),
                read(digit, true),
                named(label, &["</>"]),
            ]
            .concat()
        };
        // The interval after `epsilons` arcs that read and write nothing,
        // which make its arcs distinct.
        let interval = |epsilons: usize| {
            let epsilon = Arc {
                ilabel: 0,
                olabel: 0,
                weight: 0.0,
            };
            [
                vec![epsilon; epsilons],
                named(label, &["<Interval>", "@from"]),
                count("5"),
                read(" ", false),
                named(label, &["@to"]),
                count("3"),
                named(label, &["</>"]),
            ]
            .concat()
        };
        let third = if counts {
            [count("5"), read(" ", false), count("3")].concat()
        } else {
            interval(2)
        };
        [interval(0), interval(1), third]
            .into_iter()
            .zip(0..)
            .map(|(arcs, weight)| Path {
                arcs,
                weight: weight as f32,
            })
            .collect()
    };
    fake_grammar_with_row_paths(b"", paths, row_paths)
}

/// A sentence listed twice, its first paths refused, is composed with the
/// rows classifier once.
#[test]
fn every_listing_of_a_sentence_takes_its_rows_from_one_composition() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COMPOSED: AtomicUsize = AtomicUsize::new(0);
    let grammar = falling_grammar_with_row_paths(true, |marked| {
        COMPOSED.fetch_add(1, Ordering::Relaxed);
        marked
    });
    let config = crate::backend::NBestConfig {
        n: 2,
        ..Default::default()
    };
    let analysis = classify_with(&grammar, "5 3", &config).unwrap();
    assert_eq!(analysis.spans.len(), 2);
    assert_eq!(COMPOSED.load(Ordering::Relaxed), 1);
}

#[test]
fn a_search_whose_paths_are_refused_is_widened_and_kept_as_long() {
    let kept_ranks = |grammar: &Grammar| {
        let config = crate::backend::NBestConfig {
            n: 2,
            ..Default::default()
        };
        let (_, kept) =
            classify_timed_with_scorer(grammar, "5 3", &config, &mut Timings::default(), None)
                .unwrap();
        kept.iter()
            .map(|path| (path.rank, path.refused))
            .collect::<Vec<_>>()
    };
    // The two listed are refused: the wider search finds the counts, and
    // the paths list each refused one with its rule.
    let refused = Some(Refusal::StructuralRule);
    assert_eq!(
        kept_ranks(&falling_grammar(true)),
        [(0, refused), (1, refused), (2, None)]
    );
    // Every path refused: the wider search keeps as many as were listed.
    assert_eq!(
        kept_ranks(&falling_grammar(false)),
        [(0, None), (1, None), (2, Some(Refusal::BeyondNBest))]
    );
}

/// The paths a region read alone lists from `composed`: the n best, or,
/// where every one reads a glued point as a mark, the paths of the search
/// without those marks ([`without_glued_points`]).
fn listed_alone(
    grammar: &Grammar,
    composed: &dyn Lattice,
    text: &str,
    n_best: &crate::backend::NBestConfig,
    timings: &mut Timings,
) -> (Vec<Path>, Option<usize>) {
    let listed = search(composed, n_best, timings).unwrap();
    let chars: Vec<char> = text.chars().collect();
    let codepoints = |range: quark::ByteRange| {
        CodepointRange::new(
            text[..range.start].chars().count(),
            text[..range.end].chars().count(),
        )
    };
    let linearization = Linearization::of(grammar.catalogues());
    let quotations = crate::quotation::Quotations::of(&chars, linearization);
    let facts = refusal::Facts::of(&chars, &quotations, linearization);
    let shapes = refusal::Shapes::new(&chars, &codepoints, linearization, &facts, &quotations, 0);
    without_glued_points(
        grammar,
        composed,
        &listed.0.iter().collect::<Vec<_>>(),
        text,
        &shapes,
        n_best,
        timings,
    )
    .unwrap()
    .map_or(listed, |(_, again, _)| again)
}

/// Every path the classifier lists either names the rule that removed
/// it, or reads, in each region, a candidate of that region (its wording
/// aside), or that region names the candidates a rule refused.
fn every_path_is_offered_or_refused(grammar: &Grammar, sentence: &str) {
    let mut config = grammar.config.n_best;
    config.n = 8;
    let (analysis, kept) =
        classify_timed_with_scorer(grammar, sentence, &config, &mut Timings::default(), None)
            .unwrap();
    assert!(!kept.is_empty(), "{sentence}: no path kept");
    for path in kept.iter().filter(|path| path.refused.is_none()) {
        for span in &analysis.spans {
            let inside: Vec<(quark::Token, CodepointRange)> = path
                .stream
                .tokens
                .iter()
                .zip(&path.spans)
                .filter(|(_, range)| span.range.start <= range.start && range.end <= span.range.end)
                .map(|(token, range)| (token.clone(), *range))
                .collect();
            // A candidate a rule refused names it in its region's diagnostics,
            // with the path's own reading.
            let refused_here = span.diagnostics.iter().any(|diagnostic| {
                let (SpanDiagnostic::InvalidCandidate { rendering, .. }
                | SpanDiagnostic::Refused { rendering, .. }) = diagnostic;
                from_quark(&rendering.parse().unwrap(), Strictness::Lenient)
                    .is_ok_and(|node| reads(&inside, &node))
            });
            let offered = inside.is_empty()
                || span
                    .candidates
                    .iter()
                    .any(|candidate| reads(&inside, &candidate.node))
                || refused_here;
            assert!(
                offered,
                "{sentence}: path {} reads {:?} in {:?}, no candidate and no refusal",
                path.rank, inside, span.range
            );
        }
    }
}

#[test]
fn every_listed_reading_is_offered_or_refused_by_a_rule() {
    every_path_is_offered_or_refused(&falling_grammar(true), "5 3");
    every_path_is_offered_or_refused(&falling_grammar(false), "5 3");
}

pub(super) fn merged(into: &str, other: &str) -> String {
    let mut into = node(into);
    merge_wording(&mut into, &node(other)).unwrap();
    to_quark(&into).to_string()
}

pub(super) fn drawn(rendering: &str) -> Drawn {
    let wire: quark::Node = rendering.parse().unwrap();
    Drawn {
        weight: 0.0,
        rank: 0,
        rendering: rendering.into(),
        node: from_quark(&wire, Strictness::Strict)
            .map_err(|error| Unread::Schema(error.to_string())),
        violations: Vec::new(),
        rows: Some(Vec::new()),
    }
}

pub(super) fn parsed(kind: TokenKind, start: usize, end: usize) -> ParsedToken {
    ParsedToken {
        kind,
        range: CodepointRange::new(start, end),
    }
}

pub(super) fn symbol_kind(symbol: &str, reading: &str) -> TokenKind {
    TokenKind::Node(
        quark::Node::new("Text")
            .field("symbol", symbol.as_bytes())
            .field("reading", reading.as_bytes()),
    )
}

pub(super) fn node_kind(type_name: &str) -> TokenKind {
    TokenKind::Node(quark::Node::new(type_name))
}

pub(super) fn best_path(tokens: Vec<ParsedToken>) -> ParsedPath {
    ranked_path(0, tokens)
}

pub(super) fn ranked_path(rank: u32, tokens: Vec<ParsedToken>) -> ParsedPath {
    ParsedPath {
        rank,
        weight: 0.0,
        tokens,
        rows: Some(Vec::new()),
    }
}

pub(super) fn ranges(pairs: &[(usize, usize)]) -> Vec<CodepointRange> {
    pairs
        .iter()
        .map(|(start, end)| CodepointRange::new(*start, *end))
        .collect()
}

/// A run no path reads is kept as written around a `spell()` directive
/// whose text holds a space and a run no path reads alone (`spell(~SAVE
/// 20)`): the directive stays whole, never cut at its space.
#[test]
fn a_directive_with_a_space_is_no_unread_run() {
    let grammar = fake_classifier_grammar_with_tables(b"", |label, input| {
        // Every word of the input, none read where a `~` is.
        if input.contains(&Label::from(b'~')) {
            return Vec::new();
        }
        let space = Label::from(b' ');
        let mut arcs = Vec::new();
        for (at, byte) in input.iter().enumerate() {
            if *byte != space && (at == 0 || input[at - 1] == space) {
                arcs.push(inserted(label("<WORD>")));
            }
            arcs.push(Arc {
                ilabel: *byte,
                olabel: if *byte == space { 0 } else { *byte },
                weight: 0.0,
            });
        }
        vec![Path { arcs, weight: 0.0 }]
    });
    let sentence = "Code spell(~SAVE 20) ends ~20days";
    let analysis = grammar.normalize(sentence).unwrap().analysis;
    let written: Vec<&str> = analysis
        .tokens
        .iter()
        .map(|token| token.range().slice(sentence))
        .collect();
    assert!(written.contains(&"spell(~SAVE 20)"), "{written:?}");
    assert!(written.contains(&"~20days"), "{written:?}");
    assert!(!written.contains(&"spell(~SAVE"), "{written:?}");
}

/// A sentence whose only readable text is a directive reads the directive
/// around the run no path reads (`spell(ab) ~20days`).
#[test]
fn a_directive_alone_is_read_around_an_unread_run() {
    let grammar = fake_classifier_grammar_with_tables(b"", |_, input| {
        if input.contains(&Label::from(b'~')) {
            return Vec::new();
        }
        let arcs = input
            .iter()
            .map(|byte| Arc {
                ilabel: *byte,
                olabel: 0,
                weight: 0.0,
            })
            .collect();
        vec![Path { arcs, weight: 0.0 }]
    });
    let sentence = "spell(ab) ~20days";
    let analysis = grammar.normalize(sentence).unwrap().analysis;
    assert_ne!(analysis.status, AnalysisStatus::NoPath);
    let written: Vec<&str> = analysis
        .tokens
        .iter()
        .map(|token| token.range().slice(sentence))
        .collect();
    assert_eq!(written, ["spell(ab)", "~20days"]);
}

/// A grammar whose classifier reads any input that does not hold
/// `unreadable`, every byte to no label.
fn grammar_unreading(unreadable: &'static str) -> Grammar {
    fake_classifier_grammar_with_tables(b"", move |_, input| {
        let bytes: Vec<u8> = input.iter().map(|label| *label as u8).collect();
        if bytes
            .windows(unreadable.len())
            .any(|window| window == unreadable.as_bytes())
        {
            return Vec::new();
        }
        let arcs = input
            .iter()
            .map(|byte| Arc {
                ilabel: *byte,
                olabel: 0,
                weight: 0.0,
            })
            .collect();
        vec![Path { arcs, weight: 0.0 }]
    })
}

/// The written words of `sentence`'s analysis under `grammar`, which must
/// find a path.
fn written_around(grammar: &Grammar, sentence: &str) -> Vec<String> {
    let analysis = grammar.normalize(sentence).unwrap().analysis;
    assert_ne!(analysis.status, AnalysisStatus::NoPath, "{sentence}");
    analysis
        .tokens
        .iter()
        .map(|token| token.range().slice(sentence).to_string())
        .collect()
}

/// In a script written without spaces the sentence is one run between
/// spaces, so a piece no path reads is found among its letters: the rest of
/// the sentence is read (ja `価格は～20年です`), as a run between spaces is in
/// a spaced script (`It costs ~20years now`).
#[test]
fn an_unspaced_sentence_is_read_around_the_piece_no_path_reads() {
    let grammar = grammar_unreading("~2");
    assert_eq!(written_around(&grammar, "価格は~20年です"), ["~20"]);
    assert_eq!(
        written_around(&grammar, "It costs ~20years now"),
        ["~20years"]
    );
}

/// Where each word reads alone but two together do not, the fewest words
/// across them that no path reads are the piece, in either kind of script.
#[test]
fn words_no_path_reads_together_are_one_piece() {
    let unspaced = grammar_unreading("~大");
    assert_eq!(written_around(&unspaced, "東京~大阪は遠い"), ["~大"]);
    let spaced = grammar_unreading("x y");
    assert_eq!(written_around(&spaced, "a b c x y d e"), ["x y"]);
}

/// A sentence's compositions grow with its words: a long sentence whose
/// every word no path reads, in a spaced script or in one written without
/// spaces, keeps each as written and reads the rest within them.
#[test]
fn a_long_sentence_is_read_around_within_its_compositions() {
    let grammar = grammar_unreading("~");
    for (word, separator) in [("~a", " b "), ("~", "語")] {
        let sentence = vec![word; 300].join(separator);
        let analysis = crate::normalize::analyze_timed_with_scorer(
            &grammar,
            &sentence,
            &mut Timings::default(),
            None,
        )
        .unwrap();
        assert!(!analysis.compositions_spent, "{separator:?}");
        assert_ne!(analysis.sentence.status, AnalysisStatus::NoPath);
        let unread = analysis
            .sentence
            .tokens
            .iter()
            .filter(|token| token.range().slice(&sentence) == word)
            .count();
        assert_eq!(unread, 300, "{separator:?}");
    }
}

/// A sentence's compositions count its words outside its directives, the
/// words read around: directives glued between them (`a~1spell(x)b~2...`,
/// one word as written, three around the directives) leave each word no
/// path reads kept as written, never the whole sentence for want of a
/// composition.
#[test]
fn words_glued_to_directives_are_read_around_within_the_compositions() {
    let grammar = grammar_unreading("~");
    let sentence = "a~1spell(x)b~2spell(y)c~3";
    let analysis = crate::normalize::analyze_timed_with_scorer(
        &grammar,
        sentence,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert!(!analysis.compositions_spent);
    assert_ne!(analysis.sentence.status, AnalysisStatus::NoPath);
    let written: Vec<&str> = analysis
        .sentence
        .tokens
        .iter()
        .map(|token| token.range().slice(sentence))
        .collect();
    assert_eq!(written, ["a~1", "spell(x)", "b~2", "spell(y)", "c~3"]);
}

/// The search without glued points keeps at most the n best, however many
/// the structural rules refused in the first lattice's listings: `M7.1`,
/// whose cheapest path, a street outside an address, is refused in both
/// lattices, and whose next reads the point as a mark.
#[test]
fn the_search_without_glued_points_keeps_at_most_the_n_best() {
    let grammar = fake_classifier_grammar_with_tables(GROUPED, |label, _| {
        let code = |scheme: &str| {
            [
                named(label, &["<Identifier>", "@scheme"]),
                written(scheme),
                named(label, &["@separator"]),
                written("none"),
                named(label, &["@segment"]),
                read("M7.1", true),
                named(label, &["</>"]),
            ]
            .concat()
        };
        let street = [
            named(label, &["<Street>", "@name", "<Text>", "@words"]),
            read("M7.1", true),
            named(label, &["</>", "</>"]),
        ]
        .concat();
        let marked = [
            named(label, &["<WORD>"]),
            read("M7", true),
            named(label, &["<MARK>"]),
            read(".", true),
            named(label, &["<WORD>"]),
            read("1", true),
        ]
        .concat();
        [street, marked, code("unknown"), code("product")]
            .into_iter()
            .zip([0.0, 1.0, 2.0, 3.0])
            .map(|(arcs, weight)| Path { arcs, weight })
            .collect()
    });
    let config = crate::backend::NBestConfig {
        n: 1,
        ..Default::default()
    };
    let (_, kept) =
        classify_timed_with_scorer(&grammar, "M7.1", &config, &mut Timings::default(), None)
            .unwrap();
    let admitted: Vec<f64> = kept
        .iter()
        .filter(|path| path.refused.is_none())
        .map(|path| path.weight)
        .collect();
    assert_eq!(admitted, [2.0], "{kept:?}");
}

/// A compound mark read as a symbol of its own between a letter and a digit
/// joins a code's letters to its number (`GPT-3.5`): a path that reads it
/// so is refused where another reads it inside a word. After a word of a
/// script written without spaces (ja `気温は-3.5`) it joins no code, and the
/// path stays.
#[test]
fn a_symbol_after_a_word_of_an_unspaced_script_joins_no_code() {
    let refused = |name: &'static str| {
        let grammar = fake_classifier_grammar_with_tables(
            b"linearizer_table\tcompound_hyphen\t-\n",
            move |label, _| {
                let word = |text: &str| [named(label, &["<WORD>"]), read(text, true)];
                let number = [
                    named(label, &["<Quantity>", "@integer"]),
                    read("3", true),
                    named(label, &["@decimal_tail"]),
                    read(".", false),
                    read("5", true),
                    named(label, &["</>"]),
                ]
                .concat();
                let symbol = [
                    named(label, &["<Text>", "@symbol"]),
                    read("-", true),
                    named(label, &["</>"]),
                ]
                .concat();
                vec![
                    Path {
                        arcs: [word(name).concat(), symbol, number.clone()].concat(),
                        weight: 0.0,
                    },
                    Path {
                        arcs: [word(&format!("{name}-")).concat(), number].concat(),
                        weight: 1.0,
                    },
                ]
            },
        );
        let (_, kept) = classify_timed_with_scorer(
            &grammar,
            &format!("{name}-3.5"),
            &grammar.config.n_best,
            &mut Timings::default(),
            None,
        )
        .unwrap();
        kept[0].refused
    };
    assert_eq!(refused("GPT"), Some(Refusal::GluedMark));
    assert_eq!(refused("気温は"), None);
}

/// A sentence composes at most `MOST_COMPOSED_BYTES` bytes besides two
/// searches of it: a long one runs out of them, and what it has not
/// searched is kept as written beside what it read, never taken as read
/// (2,100 words, every other one no path reads, under a grammar without
/// rows).
#[test]
fn a_sentence_past_its_compositions_keeps_what_it_did_not_search() {
    let mut grammar = grammar_unreading("~");
    grammar.rows = None;
    let sentence = vec!["~a b"; 1050].join(" ");
    let analysis = crate::normalize::analyze_timed_with_scorer(
        &grammar,
        &sentence,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert!(analysis.compositions_spent);
    assert_ne!(analysis.sentence.status, AnalysisStatus::NoPath);
    let unread: Vec<&str> = analysis
        .sentence
        .tokens
        .iter()
        .map(|token| token.range().slice(&sentence))
        .filter(|text| text.contains('~'))
        .collect();
    assert!(!unread.is_empty());
    assert!(unread.iter().map(|text| text.len()).sum::<usize>() < sentence.len());
}

/// A piece kept as written never holds a directive, whose markup the
/// sentence reads apart: where the fewest words no path reads together lie
/// either side of one (`a x spell(q) y b`, no path reading `x` with `y`),
/// each is a piece of its own.
#[test]
fn a_piece_no_path_reads_is_parted_at_a_directive() {
    let grammar = fake_classifier_grammar_with_tables(b"", |_, input| {
        let bytes: Vec<u8> = input.iter().map(|label| *label as u8).collect();
        if bytes.contains(&b'x') && bytes.contains(&b'y') {
            return Vec::new();
        }
        let arcs = input
            .iter()
            .map(|byte| Arc {
                ilabel: *byte,
                olabel: 0,
                weight: 0.0,
            })
            .collect();
        vec![Path { arcs, weight: 0.0 }]
    });
    assert_eq!(
        written_around(&grammar, "a x spell(q) y b"),
        ["x", "spell(q)", "y"]
    );
}

/// A half past the sentence's compositions, kept as written, is parted at
/// the directives inside it: their markup is never written as text.
#[test]
fn a_half_past_the_compositions_is_parted_at_its_directives() {
    let mut grammar = grammar_unreading("~");
    grammar.rows = None;
    let words: Vec<&str> = (0..2000)
        .map(|at| match at % 10 {
            9 => "spell(q)",
            _ if at % 2 == 0 => "~a",
            _ => "b",
        })
        .collect();
    let sentence = words.join(" ");
    let analysis = crate::normalize::analyze_timed_with_scorer(
        &grammar,
        &sentence,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert!(analysis.compositions_spent);
    let tokens: Vec<&str> = analysis
        .sentence
        .tokens
        .iter()
        .map(|token| token.range().slice(&sentence))
        .collect();
    assert_eq!(
        tokens.iter().filter(|text| **text == "spell(q)").count(),
        200
    );
    assert!(
        tokens
            .iter()
            .all(|text| *text == "spell(q)" || !text.contains("spell(")),
        "{tokens:?}"
    );
}

/// The bytes a sentence composes besides two searches of it are bounded however
/// few its words: thirty words of 1,000 letters each, the first of which no
/// path reads, run out of them, and the rest is still read.
#[test]
fn a_sentence_of_long_words_composes_a_bounded_number_of_bytes() {
    let grammar = grammar_unreading("~");
    let (unread, read) = ("~".repeat(1000), "b".repeat(1000));
    let words: Vec<&str> = (0..30)
        .map(|at| {
            if at == 0 {
                unread.as_str()
            } else {
                read.as_str()
            }
        })
        .collect();
    let sentence = words.join(" ");
    let analysis = crate::normalize::analyze_timed_with_scorer(
        &grammar,
        &sentence,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert!(analysis.compositions_spent);
    assert_ne!(analysis.sentence.status, AnalysisStatus::NoPath);
}

/// The search without glued points holds its paths to the words the first
/// listing read whole as the shape rules do: a number's unit may end inside
/// one (`10kmx M7.1`: both paths listed read the point as a mark, one with
/// `10kmx` a word; without the point, `10km` and `x` with the code `M7.1`
/// cut no word).
#[test]
fn a_unit_ending_inside_a_word_cuts_no_word_without_glued_points() {
    let grammar = fake_classifier_grammar_with_tables(GROUPED, |label, _| {
        let word = |text: &str| [named(label, &["<WORD>"]), read(text, true)].concat();
        let amount = [
            named(label, &["<Quantity>", "@integer"]),
            read("10", true),
            named(label, &["@unit"]),
            written("kilometer"),
            named(label, &["@unit_written"]),
            read("km", true),
            named(label, &["</>"]),
            word("x"),
        ]
        .concat();
        let space = read(" ", false);
        let marked = [
            word("M7"),
            named(label, &["<MARK>"]),
            read(".", true),
            word("1"),
        ]
        .concat();
        let code = [
            named(label, &["<Identifier>", "@scheme"]),
            written("unknown"),
            named(label, &["@separator"]),
            written("none"),
            named(label, &["@segment"]),
            read("M7.1", true),
            named(label, &["</>"]),
        ]
        .concat();
        [
            [word("10kmx"), space.clone(), marked.clone()].concat(),
            [amount.clone(), space.clone(), marked].concat(),
            [amount, space, code].concat(),
        ]
        .into_iter()
        .zip([0.0, 1.0, 2.0])
        .map(|(arcs, weight)| Path { arcs, weight })
        .collect()
    });
    let config = crate::backend::NBestConfig {
        n: 2,
        ..Default::default()
    };
    let (_, kept) = classify_timed_with_scorer(
        &grammar,
        "10kmx M7.1",
        &config,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    let admitted: Vec<f64> = kept
        .iter()
        .filter(|path| path.refused.is_none())
        .map(|path| path.weight)
        .collect();
    assert_eq!(admitted, [2.0], "{kept:?}");
}

/// A listed path reads the quotation marks the classifier read as spaces
/// where the sentence writes them, as the chosen reading does.
#[test]
fn a_path_reads_the_marks_the_classifier_read_as_spaces() {
    let mut grammar = crate::testing::toy_grammar::fake_grammar();
    grammar.config.keep_paths = true;
    let (analysis, paths) = classify_timed_with_scorer(
        &grammar,
        "say \"hi\" now",
        &grammar.config.n_best,
        &mut Timings::default(),
        None,
    )
    .unwrap();
    assert!(!paths[0].stream.to_string().contains('"'), "{paths:?}");
    let (chosen, chosen_ranges) = chosen_reading(&analysis, &paths);
    let (read, ranges) = path_reading(&analysis, &paths[0]);
    assert_eq!(read.to_string(), "# say % \" # hi % \" # now");
    assert_eq!(read.to_string(), chosen.to_string());
    assert_eq!(ranges, chosen_ranges);
}
