//! The syntactic tree: exactly the EBNF, nothing typed.

/// A half-open byte range into the classifier's input, `start..end`.
///
/// Spans are computed by [`parse_path`](crate::parse_path) from the arcs'
/// input labels (the notation's span rule): a token's
/// *segment* runs from the arc carrying its first structural label through
/// the arc carrying its `CLOSE` (or the last content arc of a single-label
/// token), and its span is the envelope of input positions those arcs
/// consumed, trimmed of leading and trailing Unicode `White_Space`. A node
/// that consumed nothing has `start == end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ByteRange {
    /// First byte of the span.
    pub start: usize,
    /// One past the last byte of the span.
    pub end: usize,
}

impl ByteRange {
    /// Whether the span covers no input.
    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }

    /// Whether two spans share at least one byte; an empty span shares none.
    pub fn overlaps(&self, other: &ByteRange) -> bool {
        !self.is_empty() && !other.is_empty() && self.start < other.end && other.start < self.end
    }

    /// The smallest range covering both.
    pub fn union(&self, other: &ByteRange) -> ByteRange {
        ByteRange {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

/// A whole stream: the classifier's output for one sentence (one token per
/// written token), or the verbalizer's input (exactly one node).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stream {
    /// Top-level tokens in path order.
    pub tokens: Vec<Token>,
}

impl Stream {
    /// A stream holding exactly the given tokens.
    pub fn new(tokens: Vec<Token>) -> Self {
        Stream { tokens }
    }

    /// A stream of one node.
    pub fn single(node: Node) -> Self {
        Stream {
            tokens: vec![Token::Node(node)],
        }
    }

    /// The one node of a verbalizer-side stream, or `None` when the stream
    /// is not exactly one node.
    pub fn single_node(&self) -> Option<&Node> {
        match self.tokens.as_slice() {
            [Token::Node(node)] => Some(node),
            _ => None,
        }
    }

    /// The same stream with every span cleared, for comparisons between a
    /// parse that had alignment and one that did not.
    pub fn without_spans(&self) -> Stream {
        Stream {
            tokens: self.tokens.iter().map(Token::without_span).collect(),
        }
    }
}

/// One top-level token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// A typed node, `OPEN … CLOSE`.
    Node(Node),
    /// A plain word: `WORD` then its bytes.
    Word(Leaf),
    /// A punctuation mark: `MARK` then its bytes.
    Mark(Leaf),
    /// A passthrough that is not a word (a pause, a phoneme string, a
    /// pronunciation, a homograph override): `DIRECTIVE` then its bytes,
    /// copied verbatim from the input.
    Directive(Leaf),
}

impl Token {
    /// The token's input span, when it was parsed from an aligned path.
    pub fn span(&self) -> Option<ByteRange> {
        match self {
            Token::Node(node) => node.span,
            Token::Word(leaf) | Token::Mark(leaf) | Token::Directive(leaf) => leaf.span,
        }
    }

    /// Whether this is a `Node` token.
    pub fn is_node(&self) -> bool {
        matches!(self, Token::Node(_))
    }

    fn without_span(&self) -> Token {
        match self {
            Token::Node(node) => Token::Node(node.without_span()),
            Token::Word(leaf) => Token::Word(leaf.without_span()),
            Token::Mark(leaf) => Token::Mark(leaf.without_span()),
            Token::Directive(leaf) => Token::Directive(leaf.without_span()),
        }
    }
}

/// The body of a single-label token.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Leaf {
    /// The content bytes: valid UTF-8 with no whitespace and no NUL (the
    /// parser insists; a hand-built leaf is checked when serialized).
    pub text: Vec<u8>,
    /// Input span, when known.
    pub span: Option<ByteRange>,
}

impl Leaf {
    /// A leaf with the given text and no span.
    pub fn new(text: impl Into<Vec<u8>>) -> Self {
        Leaf {
            text: text.into(),
            span: None,
        }
    }

    /// The text as a string, when it is valid UTF-8.
    pub fn text_str(&self) -> Option<&str> {
        std::str::from_utf8(&self.text).ok()
    }

    fn without_span(&self) -> Leaf {
        Leaf {
            text: self.text.clone(),
            span: None,
        }
    }
}

/// A typed node: `OPEN(type) members CLOSE`. Members keep emission order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// The type name, as in the symbol table without the angle brackets.
    pub type_name: String,
    /// Fields and attributes in the order the grammar emitted them.
    pub members: Vec<Member>,
    /// Input span, when known.
    pub span: Option<ByteRange>,
}

impl Node {
    /// An empty node of the given type.
    pub fn new(type_name: impl Into<String>) -> Self {
        Node {
            type_name: type_name.into(),
            members: Vec::new(),
            span: None,
        }
    }

    /// Builder: append a text-valued field.
    pub fn field(mut self, name: impl Into<String>, text: impl Into<Vec<u8>>) -> Self {
        self.members.push(Member::Field {
            name: name.into(),
            value: Value::Text(text.into()),
        });
        self
    }

    /// Builder: append a node-valued field.
    pub fn child(mut self, name: impl Into<String>, node: Node) -> Self {
        self.members.push(Member::Field {
            name: name.into(),
            value: Value::Node(node),
        });
        self
    }

    /// Builder: append an attribute.
    pub fn attribute(mut self, name: impl Into<String>, text: impl Into<Vec<u8>>) -> Self {
        self.members.push(Member::Attribute {
            name: name.into(),
            text: text.into(),
        });
        self
    }

    /// Every value of the named field, in emission order.
    pub fn fields<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Value> + 'a {
        self.members.iter().filter_map(move |member| match member {
            Member::Field { name: n, value } if n == name => Some(value),
            _ => None,
        })
    }

    /// The node of every field that holds one, in emission order.
    pub fn children(&self) -> impl Iterator<Item = &Node> {
        self.members.iter().filter_map(|member| match member {
            Member::Field { value, .. } => value.node(),
            Member::Attribute { .. } => None,
        })
    }

    /// Every value of the named attribute, in emission order.
    pub fn attributes<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + 'a {
        self.members.iter().filter_map(move |member| match member {
            Member::Attribute { name: n, text } if n == name => Some(text.as_slice()),
            _ => None,
        })
    }

    /// Deep copy with every span cleared.
    pub fn without_span(&self) -> Node {
        Node {
            type_name: self.type_name.clone(),
            members: self.members.iter().map(Member::without_span).collect(),
            span: None,
        }
    }

    /// Nesting depth: a node with no node-valued field has depth 1. Walks
    /// with an explicit stack, so a hand-built tree of any depth is measured
    /// without recursion.
    pub fn depth(&self) -> usize {
        let mut deepest = 0;
        let mut stack = vec![(self, 1usize)];
        while let Some((node, depth)) = stack.pop() {
            deepest = deepest.max(depth);
            for member in &node.members {
                if let Member::Field {
                    value: Value::Node(child),
                    ..
                } = member
                {
                    stack.push((child, depth + 1));
                }
            }
        }
        deepest
    }
}

/// One member of a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Member {
    /// `FIELD(name) value` — an analysis field.
    Field {
        /// Field name without the `@`.
        name: String,
        /// Its value.
        value: Value,
    },
    /// `ATTR(name) text` — a realization hint.
    Attribute {
        /// Attribute name without the `~`.
        name: String,
        /// Its value.
        text: Vec<u8>,
    },
}

impl Member {
    /// The member's name.
    pub fn name(&self) -> &str {
        match self {
            Member::Field { name, .. } | Member::Attribute { name, .. } => name,
        }
    }

    fn without_span(&self) -> Member {
        match self {
            Member::Field { name, value } => Member::Field {
                name: name.clone(),
                value: value.without_span(),
            },
            other => other.clone(),
        }
    }
}

/// A field value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A nested node.
    Node(Node),
    /// Raw bytes, possibly empty.
    Text(Vec<u8>),
}

impl Value {
    /// The text of a text value, `None` for a node.
    pub fn text(&self) -> Option<&[u8]> {
        match self {
            Value::Text(text) => Some(text),
            Value::Node(_) => None,
        }
    }

    /// The node of a node value, `None` for text.
    pub fn node(&self) -> Option<&Node> {
        match self {
            Value::Node(node) => Some(node),
            Value::Text(_) => None,
        }
    }

    fn without_span(&self) -> Value {
        match self {
            Value::Node(node) => Value::Node(node.without_span()),
            Value::Text(text) => Value::Text(text.clone()),
        }
    }
}
