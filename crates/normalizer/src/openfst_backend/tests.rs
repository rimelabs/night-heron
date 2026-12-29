use super::*;

fn label(raw: i32) -> openfst::Label {
    openfst::Label::from_raw(raw).expect("test label must be a valid raw label")
}

#[test]
fn a_search_with_another_prune_band_searches_again() {
    // `a` read as `x` (weight 1) or `y` (weight 2).
    let mut fst = Fst::new();
    let (start, end) = (fst.add_state(), fst.add_state());
    fst.set_start(start).unwrap();
    fst.set_final(end, openfst::Weight::ONE).unwrap();
    for (olabel, weight) in [(120, 1.0), (121, 2.0)] {
        let tr = openfst::Tr::new(label(97), label(olabel), openfst::Weight::new(weight), end);
        fst.add_arc(start, tr).unwrap();
    }
    let lattice = OpenFstLattice::new(fst);
    let all = NBestConfig {
        n: 8,
        prune_band: None,
        state_cap: 10,
    };
    assert_eq!(lattice.n_best(&all).unwrap().len(), 2);
    let pruned = NBestConfig {
        prune_band: Some(0.5),
        ..all
    };
    assert_eq!(lattice.n_best(&pruned).unwrap().len(), 1);
    assert_eq!(lattice.n_best(&all).unwrap().len(), 2);
    assert_eq!(
        lattice.n_best(&NBestConfig { n: 1, ..all }).unwrap().len(),
        1
    );
}

#[test]
fn markers_are_spliced_into_the_searched_path_its_weight_kept() {
    // `a` read as `x` after the marker `7`, which reads and weighs nothing.
    let mut fst = Fst::new();
    let states: Vec<_> = (0..3).map(|_| fst.add_state()).collect();
    fst.set_start(states[0]).unwrap();
    fst.set_final(states[2], openfst::Weight::ONE).unwrap();
    let tr = |ilabel, olabel, weight, next| {
        openfst::Tr::new(
            label(ilabel),
            label(olabel),
            openfst::Weight::new(weight),
            next,
        )
    };
    fst.add_arc(states[0], tr(0, 7, 0.0, states[1])).unwrap();
    fst.add_arc(states[1], tr(97, 120, 1.0, states[2])).unwrap();
    let sorted = fst.into_sorted(SortOrder::InputLabel).unwrap();
    let transducer = OpenFstTransducer {
        lookahead: LookAheadFst::try_new(&sorted, &run_labels()).unwrap(),
        fst: sorted,
        input_symbols: None,
        output_symbols: None,
    };
    let searched = |olabel| Path {
        arcs: vec![Arc {
            ilabel: 97,
            olabel,
            weight: 1.0,
        }],
        weight: 2.5,
    };
    let marked = transducer
        .lattice(&[97])
        .unwrap()
        .with_markers(&[searched(120), searched(121)], &[7])
        .unwrap();
    let labels: Vec<(Label, Label)> = marked[0]
        .as_ref()
        .unwrap()
        .arcs
        .iter()
        .filter(|arc| arc.ilabel != 0 || arc.olabel != 0)
        .map(|arc| (arc.ilabel, arc.olabel))
        .collect();
    assert_eq!(labels, vec![(0, 7), (97, 120)]);
    assert_eq!(marked[0].as_ref().unwrap().weight, 2.5);
    // A path the transducer does not write is not derived.
    assert_eq!(marked[1], None);
}
