use crate::Label;
use crate::render::RenderError;

/// Every way a label stream, a rendering, or a tree can be malformed.
///
/// Parsing never panics on input: each variant names the position at which
/// the stream stopped making sense. `at` is an index into whatever the
/// caller handed over — a label index for [`parse`](crate::parse), an arc
/// index for [`parse_path`](crate::parse_path), a character offset for the
/// readable form. The variant names are the error codes the conformance
/// corpus (`testdata/conformance.txt`) names directly.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A label above the byte range that the symbol table does not name, or
    /// names with a symbol that is not a structural token.
    #[error("label {label} at position {at} is not a structural token of this symbol table")]
    UnknownLabel {
        /// The offending label.
        label: Label,
        /// Position in the input sequence.
        at: usize,
    },
    /// A `CLOSE` with no open node.
    #[error("CLOSE at position {at} has no matching OPEN")]
    UnbalancedClose {
        /// Position in the input sequence.
        at: usize,
    },
    /// The stream ended inside a node.
    #[error("node opened at position {opened_at} is never closed")]
    UnterminatedNode {
        /// Position of the unmatched `OPEN`.
        opened_at: usize,
    },
    /// A `FIELD` or `ATTR` outside any node.
    #[error("member label at position {at} is outside a node")]
    MemberOutsideNode {
        /// Position in the input sequence.
        at: usize,
    },
    /// Content that nothing owns: bytes at the top level with no `WORD`,
    /// `MARK` or `DIRECTIVE` in front of them; bytes inside a node with no
    /// `FIELD`/`ATTR` pending; bytes after a node value; or a node where a
    /// member was expected.
    #[error("bytes at position {at} belong to no value")]
    BytesOutsideValue {
        /// Position in the input sequence.
        at: usize,
    },
    /// A `WORD`, `MARK` or `DIRECTIVE` label inside a node; single-label
    /// tokens are top level only.
    #[error("token label at position {at} is inside a node")]
    TokenInsideNode {
        /// Position in the input sequence.
        at: usize,
    },
    /// An `ATTR` followed by `OPEN`; attributes carry text only.
    #[error("attribute at position {at} has a node value")]
    NodeInAttr {
        /// Position of the offending `OPEN`.
        at: usize,
    },
    /// A text value that is not valid UTF-8.
    #[error("text starting at position {at} is not valid UTF-8")]
    InvalidUtf8 {
        /// Position of the text's first label.
        at: usize,
    },
    /// A text value containing a `White_Space` code point. Values are
    /// whitespace-free by design; a linted grammar never emits one.
    #[error("text starting at position {at} contains whitespace")]
    WhitespaceInValue {
        /// Position of the text's first label.
        at: usize,
    },
    /// The reserved `#quark=<major>` symbol inside a stream.
    #[error("the version symbol at position {at} is not a stream token")]
    VersionSymbolInStream {
        /// Position in the input sequence.
        at: usize,
    },
    /// A V-mode stream with no token.
    #[error("the stream is empty; the verbalizer input is exactly one node")]
    EmptyStream,
    /// A V-mode stream with more than one token.
    #[error("the stream has several tokens; the verbalizer input is exactly one node")]
    MultipleRoots,
    /// A V-mode stream whose one token is not a node.
    #[error("the stream's token is not a node")]
    RootNotNode,
    /// A path consumed a different number of input positions than the
    /// input has bytes.
    #[error("path consumes {consumed} input positions but the input has {input_length} bytes")]
    AlignmentMismatch {
        /// Input positions the arcs consumed.
        consumed: usize,
        /// Length of the input in bytes.
        input_length: usize,
    },
    /// A consuming arc whose input label is not the input's byte at that
    /// position: the path did not consume this input.
    #[error("arc {at} consumes label {found} where the input has byte {expected}")]
    InputMismatch {
        /// Arc index.
        at: usize,
        /// The input's byte at that position.
        expected: u8,
        /// The arc's input label.
        found: Label,
    },
    /// A type, field or attribute name whose symbol resolves to a label of
    /// another kind (`Node::new("WORD")`, `"epsilon"`, a byte name):
    /// serialization refuses it rather than emit a token, epsilon or byte.
    #[error("symbol {name:?} is reserved; it is not a {expected}")]
    ReservedName {
        /// The symbol as it would appear in the table.
        name: String,
        /// What the serializer needed (`type`, `field`, `attribute`).
        expected: &'static str,
    },
    /// Nodes nested deeper than [`MAX_DEPTH`](crate::MAX_DEPTH). Real
    /// structures are a handful of levels deep; the cap keeps every consumer
    /// of the tree (including the derived `Drop`) off the stack limit.
    #[error("node at position {at} nests deeper than the limit of {limit}")]
    NestingTooDeep {
        /// Position of the offending `OPEN`.
        at: usize,
        /// The limit.
        limit: usize,
    },
    /// A type, field or attribute name that the symbol table does not carry
    /// (serialization only).
    #[error("symbol {name:?} is not in the symbol table")]
    UnknownName {
        /// The symbol as it would appear in the table (`<Type>`, `@field`, `~attr`).
        name: String,
    },
    /// Two table entries with the same label or the same name.
    #[error("duplicate symbol: label {label} / name {name:?}")]
    DuplicateSymbol {
        /// The duplicated label.
        label: Label,
        /// The duplicated name.
        name: String,
    },
    /// Two `#quark=<major>` version symbols in one table.
    #[error("the symbol table declares two versions: {first} and {second}")]
    MultipleVersionSymbols {
        /// The version declared first.
        first: u32,
        /// The version declared second.
        second: u32,
    },
    /// A content byte of `0` (epsilon) in a value: the wire cannot carry
    /// it, so neither the readable form nor the serializer accepts it.
    #[error("content byte {byte} at position {at} is not a valid label")]
    InvalidContentByte {
        /// The offending byte value.
        byte: u32,
        /// Position in the input sequence.
        at: usize,
    },
    /// The readable form could not be lexed.
    #[error(transparent)]
    Render(#[from] RenderError),
}
