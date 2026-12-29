use super::*;

fn path(olabels: &[Label]) -> Path {
    Path {
        arcs: olabels
            .iter()
            .map(|olabel| Arc {
                ilabel: 0,
                olabel: *olabel,
                weight: 0.0,
            })
            .collect(),
        weight: 0.0,
    }
}

#[test]
fn output_bytes_refuse_a_label_that_is_not_a_byte() {
    assert_eq!(path(&[104, 0, 105]).output_bytes(), Ok(b"hi".to_vec()));
    assert_eq!(path(&[104, 300, 105]).output_bytes(), Err(300));
    assert_eq!(path(&[-1]).output_bytes(), Err(-1));
}
