use super::path_arcs;
use crate::backend::{Arc, Path};

#[test]
fn a_negative_label_is_an_error_never_epsilon() {
    let arc = |ilabel, olabel| Arc {
        ilabel,
        olabel,
        weight: 0.0,
    };
    let path = |arcs| Path { arcs, weight: 0.0 };
    assert!(path_arcs(&path(vec![arc(104, 104), arc(0, 0)])).is_ok());
    assert_eq!(
        path_arcs(&path(vec![arc(104, 104), arc(-1, 0)])),
        Err("negative label -1".to_string())
    );
    assert!(path_arcs(&path(vec![arc(104, -7)])).is_err());
}
