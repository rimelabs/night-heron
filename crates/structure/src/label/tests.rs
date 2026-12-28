use super::*;

#[test]
fn commas_break_and_escapes_write() {
    assert_eq!(pieces("n,y,times").pieces, ["n", "y", "times"]);
    assert_eq!(as_written("n,y,times"), "nytimes");
    assert!(is_split("n,y,times"));
    assert!(!is_split("nytimes"));
    // A written comma is one piece, not a break.
    assert_eq!(pieces("a\\,b").pieces, ["a,b"]);
    assert!(!is_split("a\\,b"));
    assert_eq!(as_written("a\\\\b,c"), "a\\bc");
    // Empty pieces are kept, for the rule that refuses them.
    assert_eq!(pieces("n,,y").pieces, ["n", "", "y"]);
    assert_eq!(pieces(",ny").pieces, ["", "ny"]);
    assert!(pieces("a\\").malformed_escape);
    assert!(pieces("a\\b").malformed_escape);
    assert!(!pieces("a\\,b\\\\").malformed_escape);
}

#[test]
fn a_written_comma_round_trips_through_the_readable_form() {
    use crate::marshal::{Strictness, from_quark, to_quark};
    use crate::node::Core;
    // The label written `a,b`: the value `a\,b`, each backslash escaped
    // again in the readable form.
    let readable = "<Identifier> @scheme unknown @separator none @segment a\\\\,b </>";
    let node = from_quark(&readable.parse().unwrap(), Strictness::Strict).unwrap();
    let Core::Identifier(identifier) = &node.core else {
        panic!("{node:?}");
    };
    assert_eq!(identifier.segments, ["a\\,b"]);
    assert_eq!(pieces(&identifier.segments[0]).pieces, ["a,b"]);
    assert_eq!(to_quark(&node).to_string(), readable);
    // Unescaped, the comma is a word break.
    let split = from_quark(
        &"<Identifier> @scheme unknown @separator none @segment a,b </>"
            .parse()
            .unwrap(),
        Strictness::Strict,
    )
    .unwrap();
    let Core::Identifier(split) = &split.core else {
        panic!();
    };
    assert_eq!(pieces(&split.segments[0]).pieces, ["a", "b"]);
}

#[test]
fn join_is_the_inverse_of_pieces() {
    for written in [
        vec!["n", "y", "times"],
        vec!["a,b", "c"],
        vec!["back\\slash"],
    ] {
        let value = join(&written);
        assert_eq!(pieces(&value).pieces, written, "{value}");
    }
    assert_eq!(join(&["n", "y", "times"]), "n,y,times");
}
