use super::*;

#[test]
fn n_best_counts_each_label_sequence_once() {
    let path = |olabel: Label, weight: f32| Path {
        arcs: vec![Arc {
            ilabel: 97,
            olabel,
            weight,
        }],
        weight,
    };
    let transducer = FakeTransducer::new()
        .with_entry(vec![97], vec![path(97, 0.0), path(97, 1.0), path(98, 2.0)]);
    let config = NBestConfig {
        n: 2,
        ..Default::default()
    };
    let found = transducer.n_best(&[97], &config).unwrap();
    assert_eq!(found, vec![path(97, 0.0), path(98, 2.0)]);
}

#[test]
fn markers_are_spliced_into_the_searched_path_its_weight_kept() {
    let arc = |ilabel: Label, olabel: Label, weight: f32| Arc {
        ilabel,
        olabel,
        weight,
    };
    let path = |arcs: Vec<Arc>, weight: f32| Path { arcs, weight };
    // The searched path keeps its arcs and weights; the marker of the
    // matched marked path, which pairs the labels apart, is spliced in before
    // the output label it precedes.
    let marked = FakeTransducer::new().with_entry(
        vec![97],
        vec![path(
            vec![arc(97, 7, 0.0), arc(0, 120, 0.5), arc(0, 0, 0.5)],
            1.0,
        )],
    );
    let searched = path(vec![arc(0, 0, 0.0), arc(97, 120, 1.0)], 1.0);
    let unread = path(vec![arc(97, 121, 1.0)], 1.0);
    assert_eq!(
        marked
            .lattice(&[97])
            .unwrap()
            .with_markers(&[searched, unread], &[7])
            .unwrap(),
        vec![
            Some(path(
                vec![arc(0, 0, 0.0), arc(0, 7, 0.0), arc(97, 120, 1.0)],
                1.0
            )),
            None
        ]
    );
}
