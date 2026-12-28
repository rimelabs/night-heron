use super::*;

#[test]
fn classifies_every_sigil() {
    assert_eq!(
        classify_symbol("<Quantity>"),
        Some(SymbolKind::Open("Quantity"))
    );
    assert_eq!(classify_symbol("</>"), Some(SymbolKind::Close));
    assert_eq!(
        classify_symbol("@integer"),
        Some(SymbolKind::Field("integer"))
    );
    assert_eq!(
        classify_symbol("~grouping"),
        Some(SymbolKind::Attribute("grouping"))
    );
    assert_eq!(classify_symbol("<WORD>"), Some(SymbolKind::Word));
    assert_eq!(classify_symbol("<MARK>"), Some(SymbolKind::Mark));
    assert_eq!(classify_symbol("<DIRECTIVE>"), Some(SymbolKind::Directive));
    assert_eq!(classify_symbol("#quark=1"), None);
    assert_eq!(classify_symbol("<epsilon>"), None);
    assert_eq!(classify_symbol("<0x01>"), None);
    assert_eq!(classify_symbol("a"), None);
    assert_eq!(classify_symbol("@"), None);
    assert_eq!(classify_symbol("<a b>"), None);
}

#[test]
fn canonical_layout() {
    let table =
        SymbolTable::canonical(1, &["Quantity", "Text"], &["integer"], &["grouping"]).unwrap();
    assert_eq!(table.label("<Quantity>"), Some(0x1F0000));
    assert_eq!(table.label("<Text>"), Some(0x1F0001));
    assert_eq!(table.label("<WORD>"), Some(0x1F0FF0));
    assert_eq!(table.label("</>"), Some(0x1F0FF3));
    assert_eq!(table.label("@integer"), Some(0x1F1000));
    assert_eq!(table.label("~grouping"), Some(0x1F2000));
    assert_eq!(table.label("#quark=1"), Some(0x1F0FFF));
    assert!(matches!(
        SymbolTable::from_pairs([(0x1F0FFF, "#quark=1"), (0x1F0FFE, "#quark=2")]),
        Err(Error::MultipleVersionSymbols {
            first: 1,
            second: 2
        })
    ));
    assert_eq!(table.major_version(), Some(1));
    assert_eq!(table.kind(0x1F0FFF), None);
    assert_eq!(table.kind(65), None);
    assert_eq!(table.type_names(), vec!["Quantity", "Text"]);
    assert_eq!(table.field_names(), vec!["integer"]);
    assert_eq!(table.attribute_names(), vec!["grouping"]);
}

#[test]
fn reads_row_markers() {
    let table = SymbolTable::from_pairs([
        (0x1F0FFF, "#quark=1"),
        (0x1F3000, "#row+9+\tQuantity{integer}\t\t"),
        (0x1F3001, "#row-9+\tQuantity{integer}\t\t"),
    ])
    .unwrap();
    assert_eq!(
        table.row(0x1F3000),
        Some(("9+\tQuantity{integer}\t\t", RowSign::Adds))
    );
    assert_eq!(
        table.row(0x1F3001),
        Some(("9+\tQuantity{integer}\t\t", RowSign::Removes))
    );
    assert_eq!(table.row(0x1F0FFF), None);
    assert_eq!(table.kind(0x1F3000), None);
}

#[test]
fn rejects_duplicates() {
    let duplicate_label = SymbolTable::from_pairs([(300, "<A>"), (300, "<B>")]);
    assert!(matches!(
        duplicate_label,
        Err(Error::DuplicateSymbol { label: 300, .. })
    ));
    let duplicate_name = SymbolTable::from_pairs([(300, "<A>"), (301, "<A>")]);
    assert!(matches!(
        duplicate_name,
        Err(Error::DuplicateSymbol { label: 301, .. })
    ));
}
