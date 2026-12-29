use super::ordinal_suffix_matches;

#[test]
fn ordinal_suffix_comparison_preserves_contextual_lowercasing() {
    assert!(ordinal_suffix_matches("ΟΣ", "ος"));
    assert!(ordinal_suffix_matches("ˢᵗ", "st"));
    assert!(!ordinal_suffix_matches("ˢᵗ", "nd"));
    assert!(ordinal_suffix_matches("o", "º"));
    assert!(ordinal_suffix_matches("A", "ª"));
    assert!(!ordinal_suffix_matches("o", "ª"));
}
