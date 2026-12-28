//! The toy corpus against the toy grammar's FARs and tables through
//! OpenFST, loaded from the workspace fixture directory.

mod common;

#[test]
fn toy_far_passes_the_toy_corpus() {
    let grammar = common::harness::toy_grammar();
    common::harness::run_corpus(&grammar, &[]);
}
