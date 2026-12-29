//! The symbol table: names for labels above the byte range.
//!
//! Naming convention (the one a grammar compiler writes into the FAR): `<Type>` for `OPEN(Type)`, `</>` for `CLOSE`, `<WORD>`, `<MARK>`,
//! `<DIRECTIVE>` for the single-label tokens, `@name` for `FIELD(name)`,
//! `~name` for `ATTR(name)`, the reserved `#quark=<major>` version symbol, and
//! a classifier's row markers, `#row+<row>` and `#row-<row>`: zero-cost labels
//! a path carries where the row `<row>` of the grammar's weights adds to its
//! weight, or takes off it, which no stream carries.
//! Byte labels may carry names too (`a`, `<0x01>`); they are never consulted.

use std::collections::HashMap;

use crate::{Error, Label};

/// The largest content label; everything above is structural.
pub const BYTE_MAX: Label = 255;

/// Base label of the type block in the canonical layout.
pub const TYPE_BASE: Label = 0x1F0000;
/// Base label of the single-label token block in the canonical layout.
pub const TOKEN_BASE: Label = 0x1F0FF0;
/// Base label of the field block in the canonical layout.
pub const FIELD_BASE: Label = 0x1F1000;
/// Base label of the attribute block in the canonical layout.
pub const ATTRIBUTE_BASE: Label = 0x1F2000;
/// Label of the version symbol in the canonical layout.
pub const VERSION_LABEL: Label = TOKEN_BASE + 15;

/// What a structural symbol denotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind<'a> {
    /// `<Type>`: open a node of this type.
    Open(&'a str),
    /// `</>`: close the innermost node.
    Close,
    /// `@name`: the next value belongs to this field.
    Field(&'a str),
    /// `~name`: the next text is this realization attribute.
    Attribute(&'a str),
    /// `<WORD>`: a plain word follows.
    Word,
    /// `<MARK>`: a punctuation mark follows.
    Mark,
    /// `<DIRECTIVE>`: a verbatim passthrough follows.
    Directive,
}

impl SymbolKind<'_> {
    /// The symbol-table spelling of this kind.
    pub fn symbol_name(&self) -> String {
        match self {
            SymbolKind::Open(name) => format!("<{name}>"),
            SymbolKind::Close => "</>".to_string(),
            SymbolKind::Field(name) => format!("@{name}"),
            SymbolKind::Attribute(name) => format!("~{name}"),
            SymbolKind::Word => "<WORD>".to_string(),
            SymbolKind::Mark => "<MARK>".to_string(),
            SymbolKind::Directive => "<DIRECTIVE>".to_string(),
        }
    }
}

/// Classify a symbol-table name. Returns `None` for names that are not
/// structural tokens: byte names, `<epsilon>`, the version symbol, or a
/// malformed name (empty, or containing whitespace or another sigil).
pub fn classify_symbol(name: &str) -> Option<SymbolKind<'_>> {
    // Structural names are ASCII alphanumerics and underscores, as the schema
    // declares them.
    let valid_name = |body: &str| {
        !body.is_empty()
            && body
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    };
    if name == "</>" {
        return Some(SymbolKind::Close);
    }
    if let Some(body) = name
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
    {
        return match body {
            "WORD" => Some(SymbolKind::Word),
            "MARK" => Some(SymbolKind::Mark),
            "DIRECTIVE" => Some(SymbolKind::Directive),
            "epsilon" | "eps" => None,
            _ if body.starts_with("0x") => None,
            _ if valid_name(body) => Some(SymbolKind::Open(body)),
            _ => None,
        };
    }
    if let Some(body) = name.strip_prefix('@') {
        return valid_name(body).then_some(SymbolKind::Field(body));
    }
    if let Some(body) = name.strip_prefix('~') {
        return valid_name(body).then_some(SymbolKind::Attribute(body));
    }
    None
}

/// Parse the reserved version symbol `#quark=<major>`.
pub fn parse_version_symbol(name: &str) -> Option<u32> {
    name.strip_prefix("#quark=")?.parse().ok()
}

/// What a row marker does to its row's share of the path's weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowSign {
    /// `#row+<row>`: the path takes the row's weight once more.
    Adds,
    /// `#row-<row>`: the path takes the row's weight once less.
    Removes,
}

impl RowSign {
    /// The marker's count toward its row: 1 for `Adds`, -1 for `Removes`.
    pub fn count(self) -> i32 {
        match self {
            RowSign::Adds => 1,
            RowSign::Removes => -1,
        }
    }
}

/// Parse a row marker's symbol: the row, and whether the marker adds it
/// (`#row+<row>`) or removes it (`#row-<row>`).
pub fn parse_row_symbol(name: &str) -> Option<(&str, RowSign)> {
    if let Some(row) = name.strip_prefix("#row+") {
        return Some((row, RowSign::Adds));
    }
    name.strip_prefix("#row-")
        .map(|row| (row, RowSign::Removes))
}

/// A snapshot of the FAR's symbol table, consulted by name.
#[derive(Debug, Clone, Default)]
pub struct SymbolTable {
    names: HashMap<Label, String>,
    labels: HashMap<String, Label>,
    major: Option<u32>,
}

impl SymbolTable {
    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Build from `(label, name)` pairs, as a FAR's table is read. Entries
    /// at or below [`BYTE_MAX`] are kept for rendering but are never
    /// structural. Duplicate labels or names are an error.
    pub fn from_pairs<S: Into<String>>(
        pairs: impl IntoIterator<Item = (Label, S)>,
    ) -> Result<Self, Error> {
        let mut table = SymbolTable::new();
        for (label, name) in pairs {
            table.insert(label, name.into())?;
        }
        Ok(table)
    }

    /// The canonical layout (types from `0x1F0000`, tokens at
    /// `0x1F0FF0`, fields from `0x1F1000`, attributes from `0x1F2000`, the
    /// version symbol at `0x1F0FFF`), in the order given: the layout a
    /// generator writes into a FAR.
    pub fn canonical(
        major: u32,
        types: &[&str],
        fields: &[&str],
        attributes: &[&str],
    ) -> Result<Self, Error> {
        let mut table = SymbolTable::new();
        for (offset, name) in types.iter().enumerate() {
            table.insert(TYPE_BASE + offset as Label, format!("<{name}>"))?;
        }
        for (offset, name) in ["<WORD>", "<MARK>", "<DIRECTIVE>", "</>"]
            .iter()
            .enumerate()
        {
            table.insert(TOKEN_BASE + offset as Label, name.to_string())?;
        }
        for (offset, name) in fields.iter().enumerate() {
            table.insert(FIELD_BASE + offset as Label, format!("@{name}"))?;
        }
        for (offset, name) in attributes.iter().enumerate() {
            table.insert(ATTRIBUTE_BASE + offset as Label, format!("~{name}"))?;
        }
        table.insert(VERSION_LABEL, format!("#quark={major}"))?;
        Ok(table)
    }

    fn insert(&mut self, label: Label, name: String) -> Result<(), Error> {
        if self.names.contains_key(&label) || self.labels.contains_key(&name) {
            return Err(Error::DuplicateSymbol { label, name });
        }
        if let Some(major) = parse_version_symbol(&name) {
            if let Some(first) = self.major {
                return Err(Error::MultipleVersionSymbols {
                    first,
                    second: major,
                });
            }
            self.major = Some(major);
        }
        self.labels.insert(name.clone(), label);
        self.names.insert(label, name);
        Ok(())
    }

    /// The major version declared by the `#quark=<major>` symbol, if any.
    pub fn major_version(&self) -> Option<u32> {
        self.major
    }

    /// Name of a label.
    pub fn name(&self, label: Label) -> Option<&str> {
        self.names.get(&label).map(String::as_str)
    }

    /// The row a row marker label names, and its sign
    /// ([`parse_row_symbol`]).
    pub fn row(&self, label: Label) -> Option<(&str, RowSign)> {
        parse_row_symbol(self.name(label)?)
    }

    /// Label of a name.
    pub fn label(&self, name: &str) -> Option<Label> {
        self.labels.get(name).copied()
    }

    /// The structural kind of a label above the byte range.
    pub fn kind(&self, label: Label) -> Option<SymbolKind<'_>> {
        if label <= BYTE_MAX {
            return None;
        }
        classify_symbol(self.name(label)?)
    }

    /// Label of a structural kind, if the table carries it under a name that
    /// classifies as that kind (so `Open("WORD")` does not resolve to the
    /// `<WORD>` token).
    pub fn label_of(&self, kind: SymbolKind<'_>) -> Option<Label> {
        self.label(&kind.symbol_name())
            .filter(|&label| self.kind(label) == Some(kind))
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether the table has no entries.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Every `(label, name)` pair, in label order.
    pub fn entries(&self) -> Vec<(Label, &str)> {
        let mut entries: Vec<(Label, &str)> = self
            .names
            .iter()
            .map(|(label, name)| (*label, name.as_str()))
            .collect();
        entries.sort_unstable();
        entries
    }

    /// Every type name the table declares, in label order.
    pub fn type_names(&self) -> Vec<&str> {
        self.structural(|kind| match kind {
            SymbolKind::Open(name) => Some(name),
            _ => None,
        })
    }

    /// Every field name the table declares, in label order.
    pub fn field_names(&self) -> Vec<&str> {
        self.structural(|kind| match kind {
            SymbolKind::Field(name) => Some(name),
            _ => None,
        })
    }

    /// Every attribute name the table declares, in label order.
    pub fn attribute_names(&self) -> Vec<&str> {
        self.structural(|kind| match kind {
            SymbolKind::Attribute(name) => Some(name),
            _ => None,
        })
    }

    fn structural<'a>(
        &'a self,
        select: impl Fn(SymbolKind<'a>) -> Option<&'a str>,
    ) -> Vec<&'a str> {
        self.entries()
            .into_iter()
            .filter(|(label, _)| *label > BYTE_MAX)
            .filter_map(|(_, name)| classify_symbol(name).and_then(&select))
            .collect()
    }
}

#[cfg(test)]
mod tests;
