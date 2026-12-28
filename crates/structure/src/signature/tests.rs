use super::*;
use crate::marshal::{Strictness, from_quark};

fn node(text: &str) -> Node {
    from_quark(&text.parse().unwrap(), Strictness::Strict).unwrap()
}

#[test]
fn a_lenient_unknown_member_is_not_a_sequence_item() {
    let plain = node("<Sequence> @item <Text> @words a </> @item <Quantity> @integer 1 </> </>");
    let lenient = from_quark(
      &"<Sequence> @item <Text> @words a </> @item <Quantity> @integer 1 </> @nope <Text> @words b </> </>"
        .parse()
        .unwrap(),
      Strictness::Lenient,
    )
    .unwrap();
    assert_eq!(lenient.extra.len(), 1);
    assert_eq!(signature(&lenient), signature(&plain));
}

#[test]
fn closed_by_value_open_by_presence_hints_never() {
    assert_eq!(
            signature(&node("<Quantity> @integer 4 @decimal_tail 20 @unit curr-usd @unit_written USD ~grouping hundreds </>")).0,
            "Quantity{integer,decimal_tail,unit:curr-usd}"
        );
    assert_eq!(
        signature(&node(
            "<Quantity> @unit curr-usd @unit_written USD @integer 1200 </>"
        )),
        signature(&node(
            "<Quantity> @integer 1200 @unit curr-usd @unit_written USD ~grouping hundreds </>"
        ))
    );
    assert_eq!(
        signature(&node("<Quantity> @integer 482 </>")),
        signature(&node("<Quantity> @integer 483 </>"))
    );
    assert_eq!(
            signature(&node("<Quantity> @integer 4 @decimal_tail 2 @magnitude 6 @magnitude_written M @unit curr-usd @unit_written USD </>")).0,
            "Quantity{integer,decimal_tail,magnitude:6,unit:curr-usd}"
        );
    // The rate-denominator amount enters by presence: its digits never
    // split a signature.
    assert_eq!(
            signature(&node("<Quantity> @integer 250 @unit milligram @per_unit milliliter @unit_written mg/mL @unit_denominator_amount 5 </>")).0,
            "Quantity{integer,unit:milligram,per_unit:milliliter,unit_denominator_amount}"
        );
    assert_eq!(
        signature(&node(
            "<Quantity> @integer 250 @unit milligram @per_unit milliliter @unit_written mg/mL @unit_denominator_amount 5 </>"
        )),
        signature(&node(
            "<Quantity> @integer 250 @unit milligram @per_unit milliliter @unit_written mg/mL @unit_denominator_amount 100 </>"
        ))
    );
}

#[test]
fn per_unit_is_part_of_the_unit_core() {
    // Each denominator enters by value, in written order: a different
    // denominator, or the same ones in another order, is another label.
    assert_eq!(
      signature(&node("<Quantity> @integer 5 @unit microgram @per_unit kilogram @per_unit minute @unit_written mcg/kg/min </>")).0,
      "Quantity{integer,unit:microgram,per_unit:kilogram,per_unit:minute}"
    );
    assert_ne!(
        signature(&node(
            "<Quantity> @integer 5 @unit curr-usd @per_unit hour @unit_written $/hr </>"
        )),
        signature(&node(
            "<Quantity> @integer 5 @unit curr-usd @per_unit day @unit_written $/hr </>"
        ))
    );
    assert_eq!(
        signature(&node(
            "<Quantity> @integer 50 @unit curr-usd @denomination minor @unit_written ¢ </>"
        ))
        .0,
        "Quantity{integer,unit:curr-usd,denomination:minor}"
    );
}

#[test]
fn derived_facts_and_repeated_fields() {
    assert_eq!(
        signature(&node("<Quantity> @numerator 4 @denominator 20 </>")).0,
        "Quantity{numerator,denominator}"
    );
    assert_eq!(
        signature(&node("<Quantity> @numerator 12 @denominator 4 </>")).0,
        "Quantity{numerator:improper,denominator}"
    );
    assert_eq!(
            signature(&node("<Identifier> @scheme telephone @separator paren @segment 412 @separator space @segment 553 </>")).0,
            "Identifier{scheme:telephone,separator:paren,segment:digits,separator:space,segment:digits}"
        );
    assert_eq!(
            signature(&node("<Identifier> @scheme product @separator none @segment AB @separator none @segment 12 @separator none @segment C3 </>")).0,
            "Identifier{scheme:product,separator:none,segment:letters,separator:none,segment:digits,separator:none,segment:mixed}"
        );
    // A segment's kind is that of the label as written: word breaks are
    // wording.
    assert_eq!(
        signature(&node(
            "<Identifier> @scheme unknown @separator hash @segment 20,25 </>"
        ))
        .0,
        "Identifier{scheme:unknown,separator:hash,segment:digits}"
    );
    assert_eq!(
        signature(&node(
            "<Identifier> @scheme electronic @electronic_kind domain @host n,y,times @host com </>"
        )),
        signature(&node(
            "<Identifier> @scheme electronic @electronic_kind domain @host nytimes @host com </>"
        ))
    );
    assert_eq!(
            signature(&node("<IndexVector> @scheme version @separator dot @component 3 @component b @component rc1 </>")).0,
            "IndexVector{scheme:version,separator:dot,component:digits,component:letter,component:word}"
        );
    assert_eq!(
        signature(&node(
            "<TemporalName> @written_order mdy @month 4 @day 20 @year 26 </>"
        ))
        .0,
        "TemporalName{written_order:mdy,day,month:4,year:abbreviated}"
    );
    assert_eq!(
        signature(&node("<TemporalName> @year 2026 </>")).0,
        "TemporalName{year}"
    );
}

#[test]
fn nested_attachments_sequence_and_unknown() {
    assert_eq!(
            signature(&node("<HeadedNumber> @head_position before @head <Text> @words Flight </> @number <Identifier> @scheme transit @separator none @segment 482 </> </>")).0,
            "HeadedNumber{head=Text{words},number=Identifier{scheme:transit,separator:none,segment:digits},head_position:before}"
        );
    assert_eq!(
        signature(&node(
            "<Sequence> @item <Text> @words Flight </> @item <Quantity> @integer 482 </> </>"
        ))
        .0,
        "Sequence{Text{words}+Quantity{integer}}"
    );
    assert_eq!(
        signature(&node(
            "<Quantity> @integer 747 @suffix s @suffix_function plural </>"
        ))
        .0,
        "Quantity{integer,suffix,suffix_function:plural}"
    );
    assert_eq!(
        signature(&node("<Mystery> @a 1 @b <Quantity> @integer 1 </> </>")).0,
        "?Mystery{a,b=Quantity{integer}}"
    );
}

#[test]
fn factoring_does_not_change_the_signature() {
    let once = node(
        "<Interval> @from <Quantity> @integer 1 </> @to <Quantity> @integer 2 </> @unit hour @unit_written hour </>",
    );
    let mut twice = once.clone();
    twice.realization.unit_once = crate::hint::Hint::Prefer(crate::vocabulary::UnitOnce::False);
    assert_eq!(signature(&once), signature(&twice));
    assert_eq!(
        signature(&once).0,
        "Interval{from=Quantity{integer,unit:hour},to=Quantity{integer,unit:hour}}"
    );
}
