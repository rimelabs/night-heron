//! How a language writes a number's digits, as its tables give it: the
//! mark that parts its fraction, the mark that groups its digits and the
//! size of its groups.

use night_heron_structure::catalogue::Catalogues;

/// The [`crate::normalize::LINEARIZER_TABLE`] key whose class is the mark
/// that parts a number's whole from its fraction (CLDR's decimal symbol: en
/// `.`, de `,`).
pub const DECIMAL_MARK: &str = "decimal_mark";

/// The [`crate::normalize::LINEARIZER_TABLE`] key whose class is the mark
/// that groups a number's digits (CLDR's group symbol: en `,`, de `.`).
pub const GROUP_MARK: &str = "group_mark";

/// The [`crate::normalize::LINEARIZER_TABLE`] key whose class is how many
/// digits a number's last group holds (CLDR's primary grouping: en 3).
pub const GROUP_SIZE: &str = "group_size";

/// The [`crate::normalize::LINEARIZER_TABLE`] key whose class is how many
/// digits each group before the last holds (CLDR's secondary grouping: en
/// 3, hi 2: `1,00,000`).
pub const SECONDARY_GROUP_SIZE: &str = "secondary_group_size";

/// How a language writes a number's digits: CLDR's decimal and group
/// symbols and its grouping (en `.`, `,`, 3 and 3: `10,000.5`; hi 3 and 2:
/// `1,00,000`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberFormat {
    /// The mark that parts a number's whole from its fraction
    /// ([`DECIMAL_MARK`]).
    pub decimal: char,
    /// How it groups its digits ([`GROUP_MARK`]).
    pub group: Group,
    /// The digits of its last group ([`GROUP_SIZE`]).
    pub primary: usize,
    /// The digits of each group before the last ([`SECONDARY_GROUP_SIZE`]).
    pub secondary: usize,
}

/// How a language groups a number's digits, its group mark ([`GROUP_MARK`])
/// as the classifier reads it ([`crate::whitespace::folded_to`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// A mark glued between the groups (en `,`: `10,000`), which the shape
    /// rules hold inside a number.
    Glued(char),
    /// A space (fr U+202F: `10 000`, read as a space): whether a space
    /// groups a number's digits or parts two numbers is the weights' and the
    /// scorer's to tell.
    Spaced,
}

impl NumberFormat {
    /// The number format the tables give; an error where a key is missing,
    /// a mark is not one character, the two marks read as one
    /// ([`crate::whitespace::folded_to`]), or a size is not a number of
    /// digits from 1 to 255.
    pub(crate) fn parse(catalogues: &Catalogues) -> Result<Self, String> {
        let class = |key| {
            catalogues
                .class_of(crate::normalize::LINEARIZER_TABLE, key)
                .ok_or_else(|| format!("the tables have no {key}"))
        };
        let mark = |key| {
            let mark = class(key)?;
            mark.parse::<char>()
                .map_err(|_| format!("{key} {mark:?} is not one character"))
        };
        // A group of more digits than a byte counts is no number's.
        let size = |key| {
            let size = class(key)?;
            size.parse::<u8>()
                .ok()
                .filter(|size| *size > 0)
                .map(usize::from)
                .ok_or_else(|| format!("{key} {size:?} is not a number from 1 to 255"))
        };
        let read = |mark: char| crate::whitespace::folded_to(mark).unwrap_or(mark);
        let (decimal, group) = (mark(DECIMAL_MARK)?, mark(GROUP_MARK)?);
        if read(decimal) == read(group) {
            return Err(format!(
                "{DECIMAL_MARK} {decimal:?} and {GROUP_MARK} {group:?} read as one"
            ));
        }
        Ok(NumberFormat {
            decimal,
            group: match read(group) {
                ' ' => Group::Spaced,
                group => Group::Glued(group),
            },
            primary: size(GROUP_SIZE)?,
            secondary: size(SECONDARY_GROUP_SIZE)?,
        })
    }
}

impl NumberFormat {
    /// Whether `c` is a mark this format writes inside a number: its decimal
    /// mark or its glued group mark.
    pub(crate) fn holds(self, c: char) -> bool {
        c == self.decimal || self.group == Group::Glued(c)
    }
}
