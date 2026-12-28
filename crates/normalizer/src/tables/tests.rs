use super::*;

#[test]
fn tables_are_read_with_their_digest_and_refused_without_the_header() {
    let text = [
        crate::testing::toy_grammar::MINIMAL_TABLES,
        b"unit_catalogue\tcurr-usd\tcurrency\tminor_digits=2\n",
    ]
    .concat();
    let text = text.as_slice();
    let tables = LocaleTables::from_bytes(text).unwrap();
    assert_eq!(
        tables.catalogues().class_of("unit_catalogue", "curr-usd"),
        Some("currency")
    );
    assert_eq!(tables.digest(), ArtifactDigest::of_bytes(text));
    assert!(matches!(
        LocaleTables::from_bytes(b"unit_catalogue\tcurr-usd\tcurrency\n"),
        Err(Error::Tables(_))
    ));
    assert!(matches!(
        LocaleTables::from_bytes(b"# quark TABLES v1\n\xff\n"),
        Err(Error::Tables(_))
    ));
}

/// Every malformed value of the linearizer table refuses the tables where
/// they load, and its well-formed sibling loads.
#[test]
fn a_malformed_linearizer_value_refuses_the_tables() {
    let load = |row: &str| {
        LocaleTables::from_bytes(
            [
                crate::testing::toy_grammar::MINIMAL_TABLES,
                format!("linearizer_table\t{row}\n").as_bytes(),
            ]
            .concat()
            .as_slice(),
        )
    };
    for (good, bad) in [
        ("word_separator\tnone", "word_separator\tnothing"),
        ("meridiem_once\tfirst", "meridiem_once\tfirs"),
        ("possessive_suffix\t's", "possessive_suffix\ts"),
        ("group_mark\t,", "group_mark\t,,"),
        ("secondary_group_size\t2", "secondary_group_size\t0"),
        ("decimal_mark\t.", "decimal_mark\t,"),
        ("meridiem_unsaid\tminute:00", "meridiem_unsaid\tminute"),
    ] {
        assert!(load(good).is_ok(), "{good}");
        assert!(matches!(load(bad), Err(Error::Tables(_))), "{bad}");
    }
}

/// [`crate::testing::toy_grammar::MINIMAL_TABLES`] without the rows of `table`, or
/// of `key` alone where one is given.
fn minimal_without(table: &str, key: Option<&str>) -> String {
    std::str::from_utf8(crate::testing::toy_grammar::MINIMAL_TABLES)
        .unwrap()
        .lines()
        .filter(|line| {
            let mut cells = line.split('\t');
            !(cells.next() == Some(table) && key.is_none_or(|key| cells.next() == Some(key)))
        })
        .map(|line| format!("{line}\n"))
        .collect()
}

/// Tables that lack a table or a required key the runtime reads are
/// refused where they load, the error naming the table or key and the
/// language; there is no default to fall back to.
#[test]
fn tables_without_a_table_the_runtime_reads_are_refused() {
    for (table, key) in [
        ("spell_name_table", None),
        ("digit_group_table", None),
        ("mark_sound_table", None),
        ("mark_table", None),
        ("linearizer_table", Some("apostrophes")),
        ("linearizer_table", Some("word_separator")),
        ("linearizer_table", Some("backward_eras")),
        ("top_level_domain_table", None),
        ("linearizer_table", Some("abbreviated_end")),
        ("linearizer_table", Some("letter_joiner")),
    ] {
        let text = minimal_without(table, key);
        match LocaleTables::from_bytes(text.as_bytes()) {
            Err(Error::Tables(message)) => {
                assert!(message.starts_with("en: "), "{message}");
                assert!(message.contains(key.unwrap_or(table)), "{message}");
            }
            other => panic!("{table} {key:?}: {other:?}"),
        }
    }
    // Tables that name no language name none in their error.
    let text = minimal_without("linearizer_table", Some("language"));
    assert!(matches!(
      LocaleTables::from_bytes(text.as_bytes()),
      Err(Error::Tables(message)) if message.contains("name no language")
    ));
}
