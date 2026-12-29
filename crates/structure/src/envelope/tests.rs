use super::*;
use crate::marshal::{Strictness, from_quark};

fn node(text: &str) -> Node {
    from_quark(&text.parse().unwrap(), Strictness::Strict).unwrap()
}

#[test]
fn an_empty_range_overlaps_nothing() {
    let (empty, around) = (CodepointRange::new(1, 1), CodepointRange::new(0, 2));
    assert!(!empty.overlaps(&around));
    assert!(!around.overlaps(&empty));
    assert!(!empty.overlaps(&empty));
    assert!(around.overlaps(&CodepointRange::new(1, 3)));
    assert!(!around.overlaps(&CodepointRange::new(2, 3)));
}

#[test]
fn pieces_of_the_corpus_shapes() {
    let kinds = |text: &str| -> Vec<&'static str> {
        let node = node(text);
        pieces(&node)
            .into_iter()
            .map(|piece| match piece {
                Piece::Word(_) => "Word",
                Piece::Analysis(_) => "Analysis",
            })
            .collect()
    };
    assert_eq!(kinds("<Quantity> @integer 1 </>"), vec!["Analysis"]);
    assert_eq!(
        kinds(
            "<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment 482 </> </>"
        ),
        vec!["Word", "Analysis"]
    );
    assert_eq!(
        kinds(
            "<HeadedNumber> @head_position before @head <Text> @words Flights </> @number <Identifier> @scheme transit @separator none @segment 482 </> @coordinator <Text> @words and </> @number <Identifier> @scheme transit @separator none @segment 483 </> </>"
        ),
        vec!["Word", "Analysis", "Word", "Analysis"]
    );
    assert_eq!(
        kinds("<Sequence> @item <Text> @words Flight </> @item <Quantity> @integer 482 </> </>"),
        vec!["Word", "Analysis"]
    );
}

#[test]
fn codepoint_ranges_slice_by_character() {
    let input = "Pay €5 on 4/20.";
    assert_eq!(CodepointRange::new(4, 6).slice(input), "€5");
    assert_eq!(CodepointRange::new(10, 14).slice(input), "4/20");
    assert_eq!(CodepointRange::new(14, 99).slice(input), ".");
}

#[test]
fn a_byte_range_clamps_code_points_past_the_text_to_its_end() {
    // "€" is code point 1, bytes 1..4.
    let offsets = [0, 1, 4, 5];
    assert_eq!(CodepointRange::new(1, 2).byte_range(&offsets), 1..4);
    assert_eq!(CodepointRange::new(2, 9).byte_range(&offsets), 4..5);
    assert_eq!(CodepointRange::new(7, 9).byte_range(&offsets), 5..5);
    assert_eq!(CodepointRange::new(3, 1).byte_range(&offsets), 1..1);
    assert_eq!(CodepointRange::new(0, 1).byte_range(&[]), 0..0);
}
