use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc as Shared;
use std::thread;
use std::time::{Duration, Instant};

use openfst::{
    Far, Fst, FstView, Label, LinearFst, NBestOptions, SortOrder, SortedFst, StateId, Tr, Weight,
    compose, enumerate_paths, n_best, shortest_path,
};

use super::{
    FstOpsError, LookAheadFst, compose_lookahead, ffi, rm_epsilon_fast, with_markers,
    without_output_at,
};
use crate::backend::{Arc as PathArc, Path};

fn label(raw: i32) -> Label {
    Label::from_raw(raw).expect("test label must be a valid raw label")
}

fn state(raw: i32) -> StateId {
    StateId::from_raw(raw).expect("test state must be a valid raw state id")
}

/// The bytes of ASCII letters and digits: the runs of a Latin word.
fn alphanumeric() -> Vec<i32> {
    (0u8..128)
        .filter(u8::is_ascii_alphanumeric)
        .map(i32::from)
        .collect()
}

/// One label per byte.
fn labels(input: &[u8]) -> Vec<i32> {
    input.iter().copied().map(i32::from).collect()
}

/// `input` as the linear acceptor plain composition reads.
fn linear(input: &[u8]) -> Fst {
    LinearFst::from_bytes(input).unwrap().to_fst().unwrap()
}

/// Every state's final weight and arcs, in stored order.
fn layout(fst: &impl FstView) -> (Option<StateId>, Vec<(Weight, Vec<Tr>)>) {
    let states = (0..fst.num_states())
        .map(|index| {
            let id = state(i32::try_from(index).unwrap());
            (
                fst.final_weight(id).unwrap(),
                fst.arcs(id).unwrap().collect(),
            )
        })
        .collect();
    (fst.start(), states)
}

/// The toy classifier, sorted on input labels, when the workspace fixture is
/// present.
fn toy_classifier() -> Option<SortedFst> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/toy/classify.far");
    if !path.exists() {
        return None;
    }
    Some(
        Far::open(path)
            .unwrap()
            .get_sorted("TOKENIZE_AND_CLASSIFY", SortOrder::InputLabel)
            .unwrap(),
    )
}

/// Composes `input` with `grammar` plainly and with lookahead, reading
/// ahead over runs of letters and digits and over none.
fn assert_same_composition(grammar: &SortedFst, input: &[u8]) {
    for runs in [alphanumeric(), Vec::new()] {
        assert_same_composition_over(grammar, input, &runs);
    }
}

fn assert_same_composition_over(grammar: &SortedFst, input: &[u8], runs: &[i32]) {
    let lookahead = LookAheadFst::try_new(grammar, runs).unwrap();
    let plain = compose(&linear(input), grammar).unwrap();
    let looked_ahead = compose_lookahead(&labels(input), &lookahead).unwrap();
    assert_eq!(
        layout(&looked_ahead),
        layout(&plain),
        "{:?}",
        String::from_utf8_lossy(input)
    );
    assert_eq!(
        looked_ahead.input_symbols().unwrap(),
        plain.input_symbols().unwrap()
    );
    assert_eq!(
        looked_ahead.output_symbols().unwrap(),
        plain.output_symbols().unwrap()
    );
}

/// A union of token types, each opening with inserted markup (input
/// epsilons with an output label), as a classifier's: `ab` is a word
/// (inserting 300) or the opening of `abc` (inserting 301), `abd` inserts
/// 302, a branch that inserts 303 reads nothing past its markup but `z`,
/// one more reads nothing at all (an empty token, at the end of the input
/// as anywhere), and the rest pad the union past the size at which its
/// epsilon arcs are indexed by what they read. Every branch but one dies
/// on most inputs after its markup.
const MARKUP_BRANCHES: [(i32, &[u8], f32); 11] = [
    (300, b"ab", 1.0),
    (301, b"abc", 0.5),
    (302, b"abd", 0.5),
    (303, b"z", 0.0),
    (304, b"", 3.0),
    (305, b"q", 0.0),
    (306, b"qq", 0.0),
    (307, b"bz", 0.0),
    (308, b"zz", 1.0),
    (309, b"abcd", 0.25),
    (310, b"c", 0.0),
];

/// The union of `branches`, each `(markup, body, weight)`, tokens repeating
/// separated by a deleted space.
fn markup_union(branches: &[(i32, &[u8], f32)]) -> SortedFst {
    markup_fst(branches)
        .into_sorted(SortOrder::InputLabel)
        .unwrap()
}

/// [`markup_union`] before it is sorted: state 0 opens every token and state
/// 1 ends it.
fn markup_fst(branches: &[(i32, &[u8], f32)]) -> Fst {
    let mut fst = Fst::new();
    let start = fst.add_state();
    fst.set_start(start).unwrap();
    let end = fst.add_state();
    fst.set_final(end, Weight::ONE).unwrap();
    for &(markup, body, weight) in branches {
        let mut state = fst.add_state();
        fst.add_arc(
            start,
            Tr::new(Label::EPSILON, label(markup), Weight::new(weight), state),
        )
        .unwrap();
        for &byte in body {
            let next = fst.add_state();
            fst.add_arc(
                state,
                Tr::new(Label::from(byte), Label::from(byte), Weight::ONE, next),
            )
            .unwrap();
            state = next;
        }
        fst.add_arc(
            state,
            Tr::new(Label::EPSILON, Label::EPSILON, Weight::ONE, end),
        )
        .unwrap();
    }
    // Tokens repeat, separated by a deleted space.
    fst.add_arc(
        end,
        Tr::new(Label::from(b' '), Label::EPSILON, Weight::ONE, start),
    )
    .unwrap();
    fst
}

/// An arc with a raw input label, which [`Fst::add_arc`] cannot take
/// negative.
fn add_raw_arc(fst: &mut Fst, from: StateId, ilabel: i32, olabel: i32, to: StateId) {
    // SAFETY: the pointer is to the VectorFst `fst` owns, valid for the
    // mutable borrow, and the bridge adds one arc and keeps no reference.
    unsafe {
        ffi::add_raw_arc(
            fst.as_raw_vector_fst_mut().cast(),
            from.raw(),
            ilabel,
            olabel,
            0.0,
            to.raw(),
        )
    }
    .unwrap();
}

/// A grammar whose states have arcs with negative input labels, which an
/// input-label sort puts before the input epsilons, beside epsilon arcs:
/// the epsilons are still found, from a state with fewer epsilon arcs
/// than the index threshold and from one with more, and the composition
/// is the plain one state for state and arc for arc. The negative arcs
/// lead to a state no path leaves, so neither composition keeps them.
#[test]
fn negative_ilabels_do_not_hide_epsilon_arcs_in_lookahead() {
    for branches in [&MARKUP_BRANCHES[..4], &MARKUP_BRANCHES[..]] {
        let mut fst = markup_fst(branches);
        let (start, end) = (state(0), state(1));
        let dead = fst.add_state();
        // Negative labels at the state that opens every token (its epsilon
        // arcs) and at the one that ends it (a consuming arc).
        for (from, ilabel) in [(start, -7), (start, -1), (end, -3), (dead, -2)] {
            add_raw_arc(&mut fst, from, ilabel, 400 - ilabel, dead);
        }
        let grammar = fst.into_sorted(SortOrder::InputLabel).unwrap();
        for runs in [alphanumeric(), Vec::new()] {
            let lookahead = LookAheadFst::try_new(&grammar, &runs).unwrap();
            for input in [&b"ab"[..], b"abc", b"abd ab z", b"z z", b" ", b"", b"abe"] {
                let linear = LinearFst::from_bytes(input).unwrap().to_fst().unwrap();
                let plain = compose(&linear, &grammar).unwrap();
                let looked_ahead = compose_lookahead(&labels(input), &lookahead).unwrap();
                assert_eq!(
                    layout(&looked_ahead),
                    layout(&plain),
                    "{} branches, {:?}",
                    branches.len(),
                    String::from_utf8_lossy(input)
                );
            }
            let accepted = compose_lookahead(&labels(b"abd ab"), &lookahead).unwrap();
            assert!(accepted.num_states() > 0, "the epsilon arcs were found");
        }
    }
}

#[test]
fn add_raw_arc_refuses_a_state_the_fst_does_not_have() {
    let mut fst = Fst::new();
    let only = fst.add_state();
    for (from, to) in [(state(1), only), (only, state(1))] {
        // SAFETY: the pointer is to the VectorFst `fst` owns, valid for the
        // mutable borrow; the bridge refuses the states before touching it.
        let added = unsafe {
            ffi::add_raw_arc(
                fst.as_raw_vector_fst_mut().cast(),
                from.raw(),
                1,
                1,
                0.0,
                to.raw(),
            )
        };
        assert!(added.is_err());
    }
    assert_eq!(fst.arcs(only).unwrap().count(), 0);
}

#[test]
fn the_marker_search_refuses_offsets_that_do_not_partition_the_arcs() {
    let mut lattice = Fst::new();
    let state = lattice.add_state();
    lattice.set_start(state).unwrap();
    let arc = || ffi::Arc {
        ilabel: 97,
        olabel: 120,
        weight: 0.0,
        nextstate: 0,
    };
    let set = |path_offsets: Vec<i64>, final_weights: Vec<f32>| ffi::PathSet {
        arcs: vec![arc(), arc()],
        path_offsets,
        final_weights,
    };
    let splice = |set: ffi::PathSet| {
        // SAFETY: the pointer is to the FST `lattice` owns, borrowed for the
        // call, which only reads it.
        unsafe { ffi::splice_markers(lattice.as_raw_expanded_fst().cast(), &set, &[900]) }
            .map(|out| out.derived)
    };
    assert_eq!(
        splice(set(vec![0, 1, 2], vec![0.0, 0.0])).unwrap(),
        [false, false]
    );
    for (offsets, weights) in [
        (vec![0, 3], vec![0.0]),
        (vec![1, 2], vec![0.0]),
        (vec![0, 2, 1, 2], vec![0.0, 0.0, 0.0]),
        (vec![0, 2], vec![0.0, 0.0]),
        (vec![], vec![]),
    ] {
        assert!(
            splice(set(offsets.clone(), weights)).is_err(),
            "{offsets:?}"
        );
    }
}

#[test]
fn from_raw_vector_fst_rejects_null() {
    // SAFETY: null is one of the inputs the adoption documents.
    let adopted = unsafe { Fst::from_raw_vector_fst(std::ptr::null_mut()) };
    assert!(matches!(adopted, Err(openfst::Error::Operation { .. })));
}

#[test]
fn compose_lookahead_rejects_non_positive_labels() {
    let mut fst = Fst::new();
    let (start, end) = (fst.add_state(), fst.add_state());
    fst.set_start(start).unwrap();
    fst.set_final(end, Weight::ONE).unwrap();
    fst.add_arc(start, Tr::new(label(97), label(97), Weight::ONE, end))
        .unwrap();
    let sorted = fst.into_sorted(SortOrder::InputLabel).unwrap();
    let grammar = LookAheadFst::try_new(&sorted, &[]).unwrap();
    assert_eq!(grammar.num_states(), 2);
    assert_eq!(
        compose_lookahead(&[97, 0], &grammar).unwrap_err(),
        FstOpsError::InvalidLabel { label: 0 }
    );
    assert_eq!(
        compose_lookahead(&[-1], &grammar).unwrap_err(),
        FstOpsError::InvalidLabel { label: -1 }
    );
    assert_eq!(compose_lookahead(&[97], &grammar).unwrap().num_states(), 2);
}

#[test]
fn a_markup_union_composes_the_same_with_lookahead() {
    let grammar = markup_union(&MARKUP_BRANCHES);
    for input in [
        &b"ab"[..],
        b"abc",
        b"abd ab z",
        b"z z abc",
        b"abcd zz q qq c",
        b"ab ",
        b" ",
        // No path: the empty FST either way.
        b"abe",
        // A byte the grammar never reads.
        b"ab \xff",
        b"",
    ] {
        assert_same_composition(&grammar, input);
    }
    let empty = compose_lookahead(
        &labels(b"abe"),
        &LookAheadFst::try_new(&grammar, &alphanumeric()).unwrap(),
    )
    .unwrap();
    assert_eq!(empty.num_states(), 0);
}

/// Branches that read a run of letters and digits and then only a `.` or
/// only a space (as an address part and a word do), one with markup inside
/// its run (`ab`, markup, `1.`) and one looping on a letter (`a` repeated,
/// then `1`), composed where the run ends at either, at a letter some branch
/// reads elsewhere, or at the input's end; alone, and padded past the size
/// at which the union's epsilon arcs are indexed by what they read.
#[test]
fn a_run_of_letters_and_digits_composes_the_same_with_lookahead() {
    let runs: [(i32, &[u8], f32); 4] = [
        (300, b"ab1", 1.0),
        (301, b"ab1.", 0.5),
        (302, b"ab1.c2", 0.5),
        (303, b"", 3.0),
    ];
    let padding: [(i32, &[u8], f32); 6] = [
        (304, b"q", 0.0),
        (305, b"qq", 0.0),
        (306, b"zz", 1.0),
        (307, b"z1", 0.0),
        (308, b"1z", 0.0),
        (309, b"c", 0.0),
    ];
    let padded: Vec<_> = runs.iter().chain(&padding).copied().collect();
    for branches in [&runs[..], &padded] {
        let mut fst = markup_fst(branches);
        let (start, end) = (state(0), state(1));
        let chain = |fst: &mut Fst, from, arcs: &[(Label, Label)]| {
            let mut state = from;
            for &(ilabel, olabel) in arcs {
                let next = fst.add_state();
                fst.add_arc(state, Tr::new(ilabel, olabel, Weight::ONE, next))
                    .unwrap();
                state = next;
            }
            fst.add_arc(
                state,
                Tr::new(Label::EPSILON, Label::EPSILON, Weight::ONE, end),
            )
            .unwrap();
        };
        let byte = |b: u8| (Label::from(b), Label::from(b));
        chain(
            &mut fst,
            start,
            &[
                (Label::EPSILON, label(310)),
                byte(b'a'),
                byte(b'b'),
                (Label::EPSILON, label(311)),
                byte(b'1'),
                byte(b'.'),
            ],
        );
        let looping = fst.add_state();
        fst.add_arc(
            start,
            Tr::new(Label::EPSILON, label(312), Weight::new(0.5), looping),
        )
        .unwrap();
        fst.add_arc(
            looping,
            Tr::new(Label::from(b'a'), Label::from(b'a'), Weight::ONE, looping),
        )
        .unwrap();
        chain(&mut fst, looping, &[byte(b'1')]);
        let grammar = fst.into_sorted(SortOrder::InputLabel).unwrap();
        for input in [
            &b"ab1"[..],
            b"ab1.",
            b"ab1.c2",
            b"ab1. ab1",
            b"ab1 ab1.c2 ab1.",
            b"ab1c",
            b"ab1.c2.",
            b"a1",
            b"aaaa1",
            b"aaaa1 ab1.",
            b"aaaa",
            b"aab1.",
        ] {
            assert_same_composition(&grammar, input);
        }
    }
}

/// Words of two-, three- and four-byte UTF-8 code points that share their
/// lead bytes (Arabic `ب` D8 A8 and `ت` D8 AA, Devanagari `म` E0 A4 AE,
/// `न` E0 A4 A8 and `ॐ` E0 A5 90), so that only the whole code point tells
/// which branch goes on; whole, and cut below the size at which the
/// union's epsilon arcs are indexed.
#[test]
fn a_union_of_multibyte_words_composes_the_same_with_lookahead() {
    let branches: Vec<(i32, &[u8], f32)> = [
        "ب", "بت", "ت", "تب", "म", "मी", "न", "नम", "ॐ", "é", "😀", "😁", "a",
    ]
    .iter()
    .enumerate()
    .map(|(index, word)| (300 + index as i32, word.as_bytes(), index as f32))
    .collect();
    for grammar in [markup_union(&branches), markup_union(&branches[4..8])] {
        for input in [
            "ب",
            "بت ت",
            "تب ب ت",
            "मी न",
            "नम ॐ म",
            "é a 😀",
            "😁 😀",
            "मी بت",
            "ث",
            "ॐम",
            "a \u{0628}",
        ] {
            assert_same_composition(&grammar, input.as_bytes());
        }
        // Incomplete and stray UTF-8: no code point to look ahead to.
        for input in [&b"\xd8"[..], b"\xe0\xa4", b"\xa8", b"a \xe0\xa4\xae\xae"] {
            assert_same_composition(&grammar, input);
        }
    }
}

#[test]
fn the_toy_classifier_composes_the_same_with_lookahead() {
    let Some(grammar) = toy_classifier() else {
        return;
    };
    assert!(grammar.output_symbols().unwrap().is_some());
    let lookahead = LookAheadFst::try_new(&grammar, &alphanumeric()).unwrap();
    assert_eq!(lookahead.num_states(), grammar.num_states());
    for input in [
        &b"We counted 482 flights."[..],
        b"Add 101 to 15.",
        b"1200 people came.",
        b"Hello world.",
        b"Is it 482?",
        b"x",
        b"42",
    ] {
        assert_same_composition(&grammar, input);
    }
    // Run labels the grammar never reads, however large, change nothing.
    let unread: Vec<i32> = alphanumeric()
        .into_iter()
        .chain([0, -1, 0x1F0000, i32::MAX])
        .collect();
    assert_same_composition_over(&grammar, b"We counted 482 flights.", &unread);
}

/// A chain of input epsilons numbered against its direction, each state
/// reaching the one numbered below it, ending in a state that reads `a`.
/// What the last state reads must reach the first across the whole chain,
/// and preparation must not take a pass over the grammar per link.
#[test]
fn a_long_epsilon_chain_numbered_backwards_prepares_in_linear_time() {
    const LINKS: usize = 200_000;
    let mut fst = Fst::new();
    let end = fst.add_state();
    fst.set_final(end, Weight::ONE).unwrap();
    let reader = fst.add_state();
    let a = Label::from(b'a');
    fst.add_arc(reader, Tr::new(a, a, Weight::ONE, end))
        .unwrap();
    let mut state = reader;
    for _ in 0..LINKS {
        let next = fst.add_state();
        fst.add_arc(
            next,
            Tr::new(Label::EPSILON, Label::EPSILON, Weight::ONE, state),
        )
        .unwrap();
        state = next;
    }
    fst.set_start(state).unwrap();
    let grammar = fst.into_sorted(SortOrder::InputLabel).unwrap();
    let started = Instant::now();
    let lookahead = LookAheadFst::try_new(&grammar, &alphanumeric()).unwrap();
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(10),
        "preparing {LINKS} links took {elapsed:?}"
    );
    let accepted = compose_lookahead(&labels(b"a"), &lookahead).unwrap();
    assert_eq!(accepted.num_states(), LINKS + 2);
    let refused = compose_lookahead(&labels(b"aa"), &lookahead).unwrap();
    assert_eq!(refused.num_states(), 0);
}

/// The best path's output labels and the eight best paths' output labels
/// with their weights.
type LatticeAnalysis = (Vec<i32>, BTreeSet<(Vec<i32>, String)>);

fn analyze_lattice(mut lattice: Fst, fast: bool) -> LatticeAnalysis {
    if fast {
        rm_epsilon_fast(&mut lattice).unwrap();
    } else {
        lattice.rm_epsilon().unwrap();
    }
    let best = shortest_path(&lattice).unwrap().expect("a path");
    let paths = n_best(&lattice, 8, &NBestOptions::new()).unwrap();
    (
        best.output_labels().map(Label::raw).collect(),
        paths
            .iter()
            .map(|path| {
                (
                    path.output_labels().map(Label::raw).collect(),
                    path.weight().to_string(),
                )
            })
            .collect(),
    )
}

fn analyze(grammar: &SortedFst, sentence: &[u8]) -> LatticeAnalysis {
    analyze_lattice(compose(&linear(sentence), grammar).unwrap(), false)
}

fn analyze_lookahead(grammar: &LookAheadFst, sentence: &[u8]) -> LatticeAnalysis {
    analyze_lattice(compose_lookahead(&labels(sentence), grammar).unwrap(), true)
}

/// Eight threads composing against one shared lookahead grammar produce
/// what one thread composing plainly produces.
#[test]
fn shared_lookahead_grammar_across_threads() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 40;
    let Some(plain) = toy_classifier() else {
        return;
    };
    let grammar = Shared::new(LookAheadFst::try_new(&plain, &[]).unwrap());
    let sentences: Vec<&[u8]> = vec![
        b"We counted 482 flights.",
        b"Add 101 to 15.",
        b"1200 people came.",
        b"42",
    ];
    let expected: Vec<_> = sentences
        .iter()
        .map(|sentence| analyze(&plain, sentence))
        .collect();
    let workers: Vec<_> = (0..THREADS)
        .map(|thread_index| {
            let grammar = Shared::clone(&grammar);
            let sentences = sentences.clone();
            let expected = expected.clone();
            thread::spawn(move || {
                for round in 0..ROUNDS {
                    let index = (thread_index + round) % sentences.len();
                    assert_eq!(
                        analyze_lookahead(&grammar, sentences[index]),
                        expected[index],
                        "thread {thread_index} round {round} sentence {index}"
                    );
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
}

/// A path of the runtime's kind: `(input, output, weight)` arcs at a total
/// weight.
fn path(arcs: &[(i32, i32, f32)], weight: f32) -> Path {
    Path {
        arcs: arcs
            .iter()
            .map(|&(ilabel, olabel, weight)| PathArc {
                ilabel,
                olabel,
                weight,
            })
            .collect(),
        weight,
    }
}

/// The `(input, output)` labels of a runtime path's arcs.
fn path_labels(path: &Path) -> Vec<(i32, i32)> {
    path.arcs
        .iter()
        .map(|arc| (arc.ilabel, arc.olabel))
        .collect()
}

/// Two derivations of `a` as `x`: one marked 900 at weight 1, one marked
/// 901 at weight 2, the marker after the arc; and `a` as `y`, unmarked.
fn marked_rule() -> Fst {
    let mut fst = Fst::new();
    let states: Vec<_> = (0..4).map(|_| fst.add_state()).collect();
    fst.set_start(states[0]).unwrap();
    fst.set_final(states[3], Weight::ONE).unwrap();
    let tr = |input: u8, output: u8, weight: f32, next| {
        Tr::new(
            Label::from(input),
            Label::from(output),
            Weight::new(weight),
            next,
        )
    };
    fst.add_arc(states[0], tr(b'a', b'x', 1.0, states[1]))
        .unwrap();
    fst.add_arc(states[0], tr(b'a', b'x', 2.0, states[2]))
        .unwrap();
    fst.add_arc(states[0], tr(b'a', b'y', 3.0, states[3]))
        .unwrap();
    fst.add_arc(
        states[1],
        Tr::new(Label::EPSILON, label(900), Weight::ONE, states[3]),
    )
    .unwrap();
    fst.add_arc(
        states[2],
        Tr::new(Label::EPSILON, label(901), Weight::ONE, states[3]),
    )
    .unwrap();
    fst
}

#[test]
fn a_path_takes_the_markers_of_its_cheapest_derivation() {
    let lattice = compose(&linear(b"a"), &marked_rule()).unwrap();
    let unmarked = |output: u8, weight: f32| path(&[(97, i32::from(output), weight)], weight);
    let found = with_markers(
        &lattice,
        &[unmarked(b'x', 1.0), unmarked(b'y', 3.0)],
        &[900, 901],
    )
    .unwrap();
    let found: Vec<Path> = found.into_iter().map(Option::unwrap).collect();
    assert_eq!(path_labels(&found[0]), [(97, 120), (0, 900)]);
    assert_eq!(found[0].weight, 1.0, "the path's own weight is kept");
    assert_eq!(path_labels(&found[1]), [(97, 121)]);
    assert_eq!(found[1].weight, 3.0);
    let absent = with_markers(&lattice, &[unmarked(b'z', 0.0)], &[900]).unwrap();
    assert_eq!(absent, [None]);
    assert!(with_markers(&lattice, &[], &[900]).unwrap().is_empty());
}

/// A linear transducer of `(input, output)` arcs, each at weight 0.
fn linear_transducer(arcs: &[(i32, i32)]) -> Fst {
    let mut fst = Fst::new();
    let mut state = fst.add_state();
    fst.set_start(state).unwrap();
    for &(input, output) in arcs {
        let next = fst.add_state();
        fst.add_arc(
            state,
            Tr::new(label(input), label(output), Weight::ONE, next),
        )
        .unwrap();
        state = next;
    }
    fst.set_final(state, Weight::ONE).unwrap();
    fst
}

/// The `(input, output)` labels of an OpenFST path's arcs.
fn tr_labels(path: &openfst::Path) -> Vec<(i32, i32)> {
    path.trs()
        .iter()
        .map(|tr| (tr.ilabel.raw(), tr.olabel.raw()))
        .collect()
}

/// `ab` read as `xz` with a marker after `x`, by a lattice that pairs the
/// labels as `marked` does, for a path that pairs them `(a:x)(b:z)`.
fn spliced_into_a_paired_path(marked: &[(i32, i32)]) -> Option<Path> {
    let (a, b, x, z) = (97, 98, 120, 122);
    let lattice = compose(&linear(b"ab"), &linear_transducer(marked)).unwrap();
    let paired = path(&[(a, x, 0.0), (b, z, 0.0)], 0.0);
    with_markers(&lattice, &[paired], &[900])
        .unwrap()
        .pop()
        .unwrap()
}

#[test]
fn a_marker_is_found_where_the_lattice_pairs_labels_apart() {
    let (a, b, x, z) = (97, 98, 120, 122);
    let marked_after_x = [(a, x), (0, 900), (b, z)];
    // The lattice reads `a` and writes `x` on arcs of their own.
    let split = spliced_into_a_paired_path(&[(a, 0), (0, x), (0, 900), (b, z)]);
    assert_eq!(path_labels(&split.unwrap()), marked_after_x);
    // The marker's arc reads `b`, whose output `z` comes on an arc after it.
    let reading = spliced_into_a_paired_path(&[(a, x), (b, 900), (0, z)]);
    assert_eq!(path_labels(&reading.unwrap()), marked_after_x);
}

#[test]
fn a_path_the_lattice_does_not_write_is_not_derived() {
    let (a, b, x, y) = (97, 98, 120, 121);
    // The lattice writes `xy` for `ab`, never the path's `xz`.
    assert_eq!(
        spliced_into_a_paired_path(&[(a, x), (0, 900), (b, y)]),
        None
    );
    // Nor does a lattice without a marker derive it.
    assert_eq!(spliced_into_a_paired_path(&[(a, x), (b, y)]), None);
}

/// A lattice cut at a label and an input position loses the arcs that
/// write the label from a state that position into the input, an arc that
/// reads nothing counting no position, and the states only they reach; the
/// label at another position stays.
#[test]
fn a_lattice_cut_leaves_out_a_label_where_the_input_stands() {
    // `ab`: `a` read as `x` or as the mark `m`, the mark also after an
    // inserted `e`; then `b` read as `m` or `z`.
    let (a, b, x, m, z, e) = (97, 98, 120, 109, 122, 101);
    let mut fst = Fst::new();
    let s: Vec<_> = (0..5).map(|_| fst.add_state()).collect();
    fst.set_start(s[0]).unwrap();
    fst.set_final(s[3], Weight::ONE).unwrap();
    for (from, ilabel, olabel, to) in [
        (0, a, x, 1),
        (0, a, m, 2),
        (0, 0, e, 4),
        (4, a, m, 2),
        (1, b, m, 3),
        (2, b, z, 3),
    ] {
        let tr = Tr::new(label(ilabel), label(olabel), Weight::ONE, s[to]);
        fst.add_arc(s[from], tr).unwrap();
    }
    let read = |cuts: &[(i32, usize)]| {
        let cut = without_output_at(&fst, cuts).unwrap();
        let paths: BTreeSet<Vec<(i32, i32)>> = enumerate_paths(&cut, None)
            .unwrap()
            .iter()
            .map(tr_labels)
            .collect();
        (paths, cut.num_states())
    };
    let (at_start, states) = read(&[(m, 0)]);
    assert_eq!(at_start, BTreeSet::from([vec![(a, x), (b, m)]]));
    assert_eq!(states, 3);
    let (after_a, _) = read(&[(m, 1)]);
    assert_eq!(
        after_a,
        BTreeSet::from([vec![(a, m), (b, z)], vec![(0, e), (a, m), (b, z)],])
    );
    let (uncut, states) = read(&[]);
    assert_eq!(uncut.len(), 3);
    assert_eq!(states, 5);
}

/// An FST with a state two paths reach at different input positions is no
/// lattice of a linear input, and cutting it is an error.
#[test]
fn a_lattice_cut_refuses_a_state_at_two_positions() {
    let mut fst = Fst::new();
    let s: Vec<_> = (0..2).map(|_| fst.add_state()).collect();
    fst.set_start(s[0]).unwrap();
    fst.set_final(s[1], Weight::ONE).unwrap();
    fst.add_arc(s[0], Tr::new(label(97), label(97), Weight::ONE, s[1]))
        .unwrap();
    fst.add_arc(s[0], Tr::new(Label::EPSILON, label(98), Weight::ONE, s[1]))
        .unwrap();
    assert!(matches!(
        without_output_at(&fst, &[(97, 0)]),
        Err(FstOpsError::Operation { .. })
    ));
}

/// The input positions at which a path of `lattice` writes `label`.
fn positions_of(lattice: &Fst, label: i32) -> BTreeSet<usize> {
    let mut positions = BTreeSet::new();
    for path in enumerate_paths(lattice, None).unwrap() {
        let mut at = 0;
        for tr in path.trs() {
            if tr.olabel.raw() == label {
                positions.insert(at);
            }
            at += usize::from(tr.ilabel != Label::EPSILON);
        }
    }
    positions
}

/// A lattice cut keeps its symbol tables: the classifier's output symbols
/// name the cut lattice's labels as they named the lattice's.
#[test]
fn a_lattice_cut_keeps_its_symbol_tables() {
    let Some(grammar) = toy_classifier() else {
        return;
    };
    let quantity = grammar
        .output_symbols()
        .unwrap()
        .expect("the classifier names its labels")
        .label("<Quantity>")
        .expect("the classifier opens a Quantity")
        .raw();
    let lattice = compose(&linear(b"We counted 482 flights."), &grammar).unwrap();
    let symbols = lattice.output_symbols().unwrap();
    assert!(symbols.is_some());
    let positions = positions_of(&lattice, quantity);
    assert!(!positions.is_empty(), "482 is read as a quantity");
    let cuts: Vec<(i32, usize)> = positions
        .iter()
        .map(|&position| (quantity, position))
        .collect();
    let cut = without_output_at(&lattice, &cuts).unwrap();
    assert_eq!(cut.output_symbols().unwrap(), symbols);
    assert_eq!(
        cut.input_symbols().unwrap(),
        lattice.input_symbols().unwrap()
    );
    assert!(cut.num_states() < lattice.num_states());
    assert!(cut.num_states() > 0, "the other readings of 482 stay");
    assert!(positions_of(&cut, quantity).is_empty());
}

#[test]
fn without_output_at_on_empty_fst_returns_empty() {
    let cut = without_output_at(&Fst::new(), &[(1, 0)]).unwrap();
    assert_eq!(cut.num_states(), 0);
    assert_eq!(cut.start(), None);
}

/// Epsilon removal leaves what OpenFST's `RmEpsilon` leaves, whose arc
/// order the searches' ties follow: on an FST without epsilons each state's
/// arcs reversed, two alike arcs merged at the lighter weight, and the
/// states no path reaches dropped; epsilons removed into their sources.
#[test]
fn epsilon_removal_keeps_the_arc_order_of_openfst() {
    let arcs = |fst: &Fst, state| fst.arcs(state).unwrap().collect::<Vec<_>>();
    let mut fst = Fst::new();
    let start = fst.add_state();
    let end = fst.add_state();
    let unreached = fst.add_state();
    fst.set_start(start).unwrap();
    fst.set_final(end, Weight::new(0.5)).unwrap();
    let x = Tr::new(label(1), label(1), Weight::new(1.0), end);
    let y = Tr::new(label(2), label(3), Weight::new(2.0), end);
    let z = Tr::new(label(4), label(4), Weight::ONE, end);
    for tr in [x, y, z] {
        fst.add_arc(start, tr).unwrap();
    }
    fst.add_arc(unreached, x).unwrap();
    let mut reversed = fst.clone();
    rm_epsilon_fast(&mut reversed).unwrap();
    assert_eq!(reversed.num_states(), 2);
    assert_eq!(arcs(&reversed, start), vec![z, y, x]);
    assert_eq!(reversed.final_weight(end).unwrap(), Weight::new(0.5));

    let mut alike = fst.clone();
    alike
        .add_arc(start, Tr::new(label(1), label(1), Weight::new(0.25), end))
        .unwrap();
    rm_epsilon_fast(&mut alike).unwrap();
    assert_eq!(
        arcs(&alike, start),
        vec![z, y, Tr::new(label(1), label(1), Weight::new(0.25), end)]
    );

    let mut epsilon = fst;
    epsilon
        .add_arc(
            start,
            Tr::new(Label::EPSILON, Label::EPSILON, Weight::new(3.0), end),
        )
        .unwrap();
    rm_epsilon_fast(&mut epsilon).unwrap();
    assert_eq!(arcs(&epsilon, start), vec![z, y, x]);
    assert_eq!(epsilon.final_weight(start).unwrap(), Weight::new(3.5));

    let mut empty = Fst::new();
    rm_epsilon_fast(&mut empty).unwrap();
    assert_eq!(empty.num_states(), 0);
}

/// A state with more arcs than the scan for arcs alike is bounded to is
/// handed to OpenFST's `RmEpsilon`, whose result is what the direct rewrite
/// gives for distinct arcs (each state's arcs reversed) and what
/// `openfst::Fst::rm_epsilon` gives for arcs alike.
#[test]
fn rm_epsilon_fast_handles_high_degree_state_over_32() {
    for degree in [33, 40] {
        let mut distinct = Fst::new();
        let start = distinct.add_state();
        let end = distinct.add_state();
        distinct.set_start(start).unwrap();
        distinct.set_final(end, Weight::ONE).unwrap();
        let arcs: Vec<Tr> = (1..=degree)
            .map(|raw| Tr::new(label(raw), label(raw + 1000), Weight::new(raw as f32), end))
            .collect();
        for &tr in &arcs {
            distinct.add_arc(start, tr).unwrap();
        }
        let mut duplicated = distinct.clone();
        for &tr in &arcs {
            duplicated
                .add_arc(start, Tr::new(tr.ilabel, tr.olabel, Weight::ONE, end))
                .unwrap();
        }
        for (fst, what) in [(distinct, "distinct"), (duplicated, "duplicated")] {
            let mut reference = fst.clone();
            reference.rm_epsilon().unwrap();
            let mut fast = fst;
            rm_epsilon_fast(&mut fast).unwrap();
            assert_eq!(
                layout(&fast),
                layout(&reference),
                "{what} at degree {degree}"
            );
            if what == "distinct" {
                let reversed: Vec<Tr> = arcs.iter().rev().copied().collect();
                assert_eq!(fast.arcs(start).unwrap().collect::<Vec<_>>(), reversed);
            } else {
                // Alike arcs merged at the lighter weight, each once.
                let merged: Vec<Tr> = fast.arcs(start).unwrap().collect();
                assert_eq!(merged.len(), degree as usize);
                assert!(merged.iter().all(|tr| tr.weight == Weight::ONE));
            }
        }
    }
}
