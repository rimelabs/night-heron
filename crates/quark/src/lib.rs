//! Quark: the interchange between a text-normalization grammar and the
//! runtime.
//!
//! A quark stream is the linear stream a classifier emits and a verbalizer
//! consumes. It is a sequence of OpenFST labels: bytes (`1..=255`) carry
//! content, and labels above the byte range are *structural tokens* named in
//! a symbol table that ships inside the grammar's FST archive:
//!
//! ```text
//! stream   = { token } ;
//! token    = node | WORD , text | MARK , text | DIRECTIVE , text ;
//! node     = OPEN , { member } , CLOSE ;
//! member   = FIELD , value | ATTR , text ;
//! value    = node | text ;
//! text     = { byte } ;
//! ```
//!
//! The language is LL(1) and alphabet-disjoint: content and structure never
//! share a label, so there is no quoting and no escaping on the wire. This
//! crate owns three views of one language:
//!
//! * [`parse`] / [`parse_path`]: label stream to a syntactic [`Stream`]
//!   (with input spans when the labels come with their alignment);
//! * [`serialize`]: [`Stream`] back to labels, such that
//!   `parse(serialize(s)) == s.without_spans()` for a tree within
//!   [`MAX_DEPTH`] (labels carry no alignment);
//! * the human-readable quark notation,
//!   [`Display`](std::fmt::Display) and [`FromStr`](std::str::FromStr):
//!   `<Quantity> @integer 4 @unit curr-usd </>`, `# hello`, `% ,`, `! \<500>`
//!   (a directive payload escapes the markers).
//!
//! Integer labels are a build artifact of the grammar; everything here
//! resolves structural tokens by *name* through a [`SymbolTable`]. The crate
//! knows nothing about the typed linguistic structure and nothing about
//! OpenFST; it compiles and tests on its own.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod error;
mod parse;
mod render;
mod serialize;
mod symbols;
mod tree;

pub use error::Error;
pub use parse::{PathArc, parse, parse_path, parse_single};
pub use render::{RenderError, escape_text};
pub use serialize::{serialize, serialize_node};
pub use symbols::{
    BYTE_MAX, RowSign, SymbolKind, SymbolTable, classify_symbol, parse_row_symbol,
    parse_version_symbol,
};
pub use tree::{ByteRange, Leaf, Member, Node, Stream, Token, Value};

/// An OpenFST label as quark sees it: `0` is epsilon, `1..=255` a content
/// byte, anything larger a structural token resolved through the
/// [`SymbolTable`].
pub type Label = u32;

/// Maximum node nesting depth the parser accepts.
pub const MAX_DEPTH: usize = 1024;
