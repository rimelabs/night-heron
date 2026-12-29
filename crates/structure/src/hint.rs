//! Realization hints.

/// A defaultable realization hint. `Unset` leaves the choice to house
/// style and the language; `Prefer` is the classifier's single preference;
/// `Free` is acceptable free variation over the listed values.
///
/// On the wire one `ATTR(name)` is `Prefer`, the same `ATTR` repeated is
/// `Free`, absent is `Unset`. Hints never enter the signature.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Hint<T> {
    /// No hint.
    #[default]
    Unset,
    /// One preferred value.
    Prefer(T),
    /// Any of these values is acceptable.
    Free(Vec<T>),
}

impl<T> Hint<T> {
    /// Whether no hint was given.
    pub fn is_unset(&self) -> bool {
        matches!(self, Hint::Unset)
    }

    /// The hinted values, in order; empty for `Unset`.
    pub fn values(&self) -> &[T] {
        match self {
            Hint::Unset => &[],
            Hint::Prefer(value) => std::slice::from_ref(value),
            Hint::Free(values) => values,
        }
    }

    /// Build from the values seen on the wire: none → `Unset`, one →
    /// `Prefer`, several → `Free`.
    pub fn from_values(mut values: Vec<T>) -> Self {
        match values.len() {
            0 => Hint::Unset,
            1 => Hint::Prefer(values.pop().expect("one value")),
            _ => Hint::Free(values),
        }
    }

    /// Map the hinted values.
    pub fn map<U>(&self, f: impl Fn(&T) -> U) -> Hint<U> {
        match self {
            Hint::Unset => Hint::Unset,
            Hint::Prefer(value) => Hint::Prefer(f(value)),
            Hint::Free(values) => Hint::Free(values.iter().map(f).collect()),
        }
    }
}

#[cfg(test)]
mod tests;
