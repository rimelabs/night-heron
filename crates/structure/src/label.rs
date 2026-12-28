//! The word breaks of a label: the value of a field the schema marks
//! `words` (`constraints::Schema::word_fields`).
//!
//! A label written with its words run together may mark where its words
//! break, with a comma between them: `n,y,times` is the host `nytimes`
//! split into `n`, `y` and `times`. Removing the commas gives the label as
//! written. A comma or a backslash written in the label itself is escaped
//! inside the value as `\,` or `\\`, so `a\,b` is the unsplit label `a,b`.
//! Word breaks are wording: a split label and the same label written whole
//! are one reading in the quark notation.

/// A label value read into its pieces, each as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pieces {
    /// The pieces between the word breaks, unescaped, in order; one piece for
    /// a label without breaks.
    pub pieces: Vec<String>,
    /// Whether an escape was left unfinished (a backslash at the end, or
    /// before a character other than a comma or a backslash).
    pub malformed_escape: bool,
}

/// The pieces of a label value: `n,y,times` is `n`, `y`, `times`; `a\,b`
/// is the one piece `a,b`.
pub fn pieces(value: &str) -> Pieces {
    let mut pieces = vec![String::new()];
    let mut malformed_escape = false;
    let mut characters = value.chars();
    while let Some(c) = characters.next() {
        match c {
            ',' => pieces.push(String::new()),
            '\\' => match characters.next() {
                Some(escaped @ (',' | '\\')) => {
                    pieces.last_mut().expect("never empty").push(escaped)
                }
                Some(other) => {
                    malformed_escape = true;
                    let piece = pieces.last_mut().expect("never empty");
                    piece.push('\\');
                    piece.push(other);
                }
                None => {
                    malformed_escape = true;
                    pieces.last_mut().expect("never empty").push('\\');
                }
            },
            c => pieces.last_mut().expect("never empty").push(c),
        }
    }
    Pieces {
        pieces,
        malformed_escape,
    }
}

/// The label as written: its pieces joined without the breaks.
pub fn as_written(value: &str) -> String {
    pieces(value).pieces.concat()
}

/// Whether the value marks at least one word break.
pub fn is_split(value: &str) -> bool {
    pieces(value).pieces.len() > 1
}

/// The value of a label written as `pieces`, a word break between each two
/// and every written comma and backslash escaped: `["n", "y", "times"]` is
/// `n,y,times`.
pub fn join(pieces: &[&str]) -> String {
    pieces
        .iter()
        .map(|piece| piece.replace('\\', "\\\\").replace(',', "\\,"))
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests;
