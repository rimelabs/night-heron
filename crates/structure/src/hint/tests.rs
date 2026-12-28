use super::*;

#[test]
fn wire_cardinality_maps_to_the_three_states() {
    assert_eq!(Hint::<u8>::from_values(vec![]), Hint::Unset);
    assert_eq!(Hint::from_values(vec![1]), Hint::Prefer(1));
    assert_eq!(Hint::from_values(vec![1, 2]), Hint::Free(vec![1, 2]));
    assert_eq!(Hint::Free(vec![1, 2]).values(), &[1, 2]);
    assert!(Hint::<u8>::Unset.values().is_empty());
}
