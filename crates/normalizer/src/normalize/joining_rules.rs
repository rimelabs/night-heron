//! How a grammar puts its spoken sentence together ([`Linearization`]),
//! read from its tables: the keys of its linearizer, mark and mark sound
//! tables, and what each says of a mark or a word.

use super::words::{full_stop, spaced_mark, spaced_word_char};
use crate::classify::refusal;
use crate::letters::{first_base, last_base};
use night_heron_structure::catalogue::Catalogues;

/// The table of a grammar's tables file that says how each mark attaches to
/// the words around it, the mark its key and its attachment role its class: a mark
/// and a mark's sound alike (en `-` sounds ",", whose row is `closes`). A
/// mark with no row attaches to nothing (`/`, `%`). Required: tables without
/// it are refused where they load.
pub const MARK_TABLE: &str = "mark_table";

/// How a mark attaches to the words around it, a class of the
/// [`MARK_TABLE`]: the grammar derives it from its language's CLDR quotation
/// delimiters and from the mark's Unicode Line_Break class (UAX #14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// `closes`: it hugs the word before it (`.`, `)`, de `“`, ja `」`).
    Previous,
    /// `opens`: it hugs the word after it (`(`, es `¿`, de `„`, ja `「`).
    Next,
    /// `quotes`: it opens a quotation and, the next time, closes it (`"`).
    Between,
}

/// How a piece attaches at each of its edges: its first word to the piece
/// before it, its last word to the piece after it. A mark's edges are both
/// the mark (`(`, `"`); a region's are the marks it opens and ends with
/// ([`Roles::of_words`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Roles {
    /// The role of the piece's first word toward the piece before it.
    leading: Option<Role>,
    /// The role of the piece's last word toward the piece after it.
    trailing: Option<Role>,
}

impl Roles {
    /// The roles of a piece that is one mark of `role`, or one word.
    pub(super) fn of(role: Option<Role>) -> Self {
        Roles {
            leading: role,
            trailing: role,
        }
    }

    /// The roles of a region spoken as `words`: its first word's where it
    /// closes (`,` of a postal code's pause) and its last word's where it
    /// opens (a written `[`), so a region of one opening or closing
    /// mark attaches as the mark does. A region pairs no quotation.
    pub(super) fn of_words(words: &[&str], role_of: impl Fn(&str) -> Option<Role>) -> Self {
        Roles {
            leading: words
                .first()
                .and_then(|first| role_of(first))
                .filter(|role| *role == Role::Previous),
            trailing: words
                .last()
                .and_then(|last| role_of(last))
                .filter(|role| *role == Role::Next),
        }
    }

    /// Whether the piece is a quotation mark.
    pub(super) fn quotes(self) -> bool {
        self.leading == Some(Role::Between)
    }
}

impl Role {
    /// The role a [`MARK_TABLE`] class names.
    fn parse(class: &str) -> Option<Self> {
        match class {
            "closes" => Some(Role::Previous),
            "opens" => Some(Role::Next),
            "quotes" => Some(Role::Between),
            _ => None,
        }
    }
}

/// The mark of a line break, which each language says as its full stop.
const LINE_BREAK: &str = "\u{2424}";

/// The table of a grammar's tables file that says how its spoken words are
/// put together. Its key [`WORD_SEPARATOR`], required, has the class `none`
/// in a language written without spaces between words (ja) and `space`
/// otherwise.
pub const LINEARIZER_TABLE: &str = "linearizer_table";
/// The [`LINEARIZER_TABLE`] key whose class says what separates two words.
pub const WORD_SEPARATOR: &str = "word_separator";

/// The [`LINEARIZER_TABLE`] key whose class says where a meridiem both ends
/// of an interval share is said once ([`MeridiemOnce`]): `first` or `last`.
/// Required: tables without it are refused where they load.
pub const MERIDIEM_ONCE: &str = "meridiem_once";

/// Where a meridiem both ends of an interval share is said once
/// (`distribution::spoken_form`), as CLDR's time with a day period places
/// it in the language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeridiemOnce {
    /// On the interval's start, where the language says a meridiem before the
    /// time (ja "ごぜんくじからじゅういちじ").
    First,
    /// On its end ("nine to eleven A-M").
    Last,
}

/// The [`LINEARIZER_TABLE`] key whose class names the marks, space-separated,
/// a grammar leaves silent whatever the [`MARK_SOUND_TABLE`] gives them: en
/// `+`, the joiner of a keyboard shortcut (`Ctrl+C` "control C") written as a
/// mark where the shortcut is no region of its own.
pub const SILENT_MARKS: &str = "silent_marks";

/// The [`LINEARIZER_TABLE`] key whose class names the marks, space-separated,
/// that join a read span or item to the word glued after them into the
/// compound they write, never the pause: en `-` (`19th-century`
/// "nineteenth-century").
pub const COMPOUND_HYPHEN: &str = "compound_hyphen";

/// The [`LINEARIZER_TABLE`] key whose class names the marks, space-separated,
/// that join two words written with a letter on each side into the
/// compound they write, never the pause: en and ja `-` (`hand-colored`,
/// `Wi-Fi`).
pub const WRITTEN_COMPOUND: &str = "written_compound";

/// What stands before a mark that may join a compound
/// ([`Linearization::joins`]).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Joined<'w> {
    /// A word as written (`hand`).
    Written(&'w str),
    /// A span or item read as the grammar reads it (`19th` "nineteenth").
    Read,
}

impl<'w> Joined<'w> {
    /// The word written, where one is.
    pub(crate) fn word(self) -> Option<&'w str> {
        match self {
            Joined::Written(word) if !word.is_empty() => Some(word),
            _ => None,
        }
    }
}

/// The [`LINEARIZER_TABLE`] key whose class is the mark whose sound is the
/// language's pause, said between the groups a region or a spelling says
/// apart (en and ja `-`: `555-0147` "five five five, zero one four seven").
/// A grammar whose tables have no such row says no pause.
pub const PAUSE_MARK: &str = "pause_mark";

/// The [`LINEARIZER_TABLE`] key whose class names the bare numbers that take
/// the pause between them where a space alone parts two of them, as a table
/// row's cells do, space-separated: each a type and its fields joined by
/// `.`, the first field one a bare number of the type writes, then those it
/// may write too, joined by `+` (en `TemporalName.year
/// Quantity.integer+decimal_tail`: `2008 2007` "two thousand eight, two
/// thousand seven").
pub const NUMBERS_IN_ROWS: &str = "numbers_in_rows";

/// The [`LINEARIZER_TABLE`] key whose class is the field of a time and its
/// written value, joined by `:`, that a time says nothing of before a
/// meridiem (en `minute:00`: `9:00am` "nine A-M"); an end of a range that
/// leaves a shared meridiem to the other end leaves it unsaid too, where it
/// is the last field the end writes (`9:00am-10:30am` "nine to ten thirty
/// A-M").
pub const MERIDIEM_UNSAID: &str = "meridiem_unsaid";

/// The [`LINEARIZER_TABLE`] key whose class names the eras whose years
/// count backward, space-separated, as the grammar's `era_table` keys them
/// (CLDR's: en `bc bce`), which the structural rules read; required, empty
/// where the language reads no such era.
pub const BACKWARD_ERAS: &str = "backward_eras";

/// The [`LINEARIZER_TABLE`] key whose class is the language's possessive
/// suffix, its apostrophe any apostrophe (en `'s`).
pub const POSSESSIVE_SUFFIX: &str = "possessive_suffix";

/// The [`LINEARIZER_TABLE`] key whose class names the language's elided
/// words, space-separated, each written with the apostrophe that joins it to
/// the word after it, its apostrophe any apostrophe (fr `l' d' qu'`, it
/// `dell' all'`: `l'OTAN`).
pub const ELIDED_PREFIXES: &str = "elided_prefixes";

/// The [`LINEARIZER_TABLE`] key whose class names the apostrophes,
/// space-separated, the characters a word holds between its letters (en
/// `' ’`). Required, empty where the language writes none.
pub const APOSTROPHES: &str = "apostrophes";

/// Whether `c` is one of `apostrophes` ([`APOSTROPHES`]).
fn listed_apostrophe(apostrophes: &str, c: char) -> bool {
    apostrophes
        .split_whitespace()
        .any(|apostrophe| apostrophe.chars().eq([c]))
}

/// What separates two spoken words of a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordSeparator {
    /// A space: "twenty to six".
    Space,
    /// Nothing, as a language written without spaces joins its words
    /// (ja "にじゅうじからろくじ"); a space stays only before a letter or
    /// digit of a script written with spaces after another or after a mark
    /// that attaches to the word before it, as a word of a spaced script is
    /// written ("Microsoft Office", "La plata, el dinero", "Café Latte").
    None,
}

/// The table of a grammar's tables file that says what each of its marks
/// sounds, the mark its key and the sound its class (ja `-` "、", `/`
/// "スラッシュ", `.` "."), an empty class a mark said as nothing (en `“`); a
/// mark the table has no row for is said as written. Required: tables
/// without it are refused where they load.
pub const MARK_SOUND_TABLE: &str = "mark_sound_table";

/// How one grammar puts its spoken sentence together, read from its tables.
#[derive(Debug, Clone, Copy)]
pub struct Linearization<'a> {
    /// What separates two words.
    pub word_separator: WordSeparator,
    /// Where a meridiem both ends of an interval share is said once.
    pub meridiem_once: MeridiemOnce,
    /// The tables, which hold the [`MARK_SOUND_TABLE`] and the
    /// [`MARK_TABLE`].
    pub(super) mark_sounds: &'a Catalogues,
    /// The marks the grammar leaves silent ([`SILENT_MARKS`]), space-separated.
    pub(super) silent_marks: Option<&'a str>,
    /// The marks that join a compound after a read span or item
    /// ([`COMPOUND_HYPHEN`]), space-separated.
    pub(super) compound_marks: Option<&'a str>,
    /// The marks that join two written words ([`WRITTEN_COMPOUND`]),
    /// space-separated.
    pub(super) written_compound_marks: Option<&'a str>,
    /// The mark whose sound is the pause ([`PAUSE_MARK`]).
    pub(super) pause_mark: Option<&'a str>,
    /// The possessive suffix
    /// ([`POSSESSIVE_SUFFIX`]).
    pub(super) possessive_suffix: Option<&'a str>,
    /// The elided words ([`ELIDED_PREFIXES`]), space-separated.
    pub(super) elided_prefixes: Option<&'a str>,
    /// The apostrophes ([`APOSTROPHES`]), space-separated.
    pub(super) apostrophes: &'a str,
    /// The bare numbers of a row ([`NUMBERS_IN_ROWS`]), space-separated.
    pub(super) row_numbers: Option<&'a str>,
    /// The field a time leaves unsaid before a meridiem and its written
    /// value ([`MERIDIEM_UNSAID`], `("minute", "00")`).
    pub(crate) meridiem_unsaid: Option<(&'a str, &'a str)>,
    /// How the language writes a number's digits.
    pub(crate) number_format: crate::number_format::NumberFormat,
    /// The marks a reading of the numbers holds where one is glued between
    /// two digits ([`refusal::BETWEEN_DIGIT_MARKS`]), space-separated.
    pub(super) between_digit_marks: Option<&'a str>,
    /// The reading of a symbol said as nothing where it stands
    /// ([`refusal::UNSPOKEN_READING`]).
    pub(crate) unspoken_reading: Option<&'a str>,
    /// The eras whose years count backward ([`BACKWARD_ERAS`]),
    /// space-separated.
    pub(super) backward_eras: &'a str,
}

/// One of the space-separated marks of `marks`.
fn listed(marks: Option<&str>, mark: &str) -> bool {
    marks.is_some_and(|marks| marks.split_whitespace().any(|listed| listed == mark))
}

/// The syntax that marks a token as an address in every language: an
/// email's `@` (RFC 5322's addr-spec), a URL's scheme separator `://`
/// (RFC 3986) and a host's opening `www.` label.
pub(crate) const ADDRESS_SYNTAX: AddressSyntax = AddressSyntax {
    email: '@',
    scheme: "://",
    host: "www.",
};

/// The marks of an address ([`ADDRESS_SYNTAX`]).
pub(crate) struct AddressSyntax {
    /// Parts an email's user from its host (`a@example.com`).
    pub(crate) email: char,
    /// Follows a URL's scheme (`https://example.com`).
    pub(crate) scheme: &'static str,
    /// Opens a web host (`www.example.com`).
    pub(crate) host: &'static str,
}

impl AddressSyntax {
    /// Whether `token`, in lowercase, is written as an address: it holds the
    /// email mark or the scheme separator, or opens with the host label.
    pub(crate) fn marks(&self, token: &str) -> bool {
        token.contains(self.email) || token.contains(self.scheme) || token.starts_with(self.host)
    }
}

impl<'a> Linearization<'a> {
    /// The linearization of a grammar with these tables, which were checked
    /// where they loaded ([`crate::LocaleTables`], [`Self::parse`]).
    pub fn of(catalogues: &'a Catalogues) -> Self {
        Self::parse(catalogues).unwrap_or_else(|error| panic!("tables checked at load: {error}"))
    }

    /// The linearization of a grammar with these tables, or what is
    /// malformed in them: a number format that is missing or malformed
    /// (`number_format::NumberFormat::parse`), a
    /// [`MERIDIEM_UNSAID`] without its `:`, a [`NUMBERS_IN_ROWS`] entry
    /// without its `.`, a [`WORD_SEPARATOR`] that is neither `none` nor
    /// `space`, a [`MERIDIEM_ONCE`] that is missing or neither `first` nor
    /// `last`, a [`POSSESSIVE_SUFFIX`] that opens with no apostrophe, or an
    /// [`ELIDED_PREFIXES`] entry that ends with none.
    pub fn parse(catalogues: &'a Catalogues) -> Result<Self, String> {
        if !catalogues.has_table(MARK_SOUND_TABLE) {
            return Err(format!("the tables have no {MARK_SOUND_TABLE}"));
        }
        if !catalogues.has_table(MARK_TABLE) {
            return Err(format!("the tables have no {MARK_TABLE}"));
        }
        if let Some((mark, class)) = catalogues
            .entries(MARK_TABLE)
            .find(|(_, class)| Role::parse(class).is_none())
        {
            return Err(format!(
                "{MARK_TABLE} {mark:?} {class:?} is not opens, closes or quotes"
            ));
        }
        let class = |key| catalogues.class_of(LINEARIZER_TABLE, key);
        let word_separator = match class(WORD_SEPARATOR) {
            Some("none") => WordSeparator::None,
            Some("space") => WordSeparator::Space,
            None => return Err(format!("the tables have no {WORD_SEPARATOR}")),
            Some(other) => {
                return Err(format!(
                    "{WORD_SEPARATOR} {other:?} is neither none nor space"
                ));
            }
        };
        let meridiem_once = match class(MERIDIEM_ONCE) {
            Some("first") => MeridiemOnce::First,
            Some("last") => MeridiemOnce::Last,
            Some(other) => {
                return Err(format!(
                    "{MERIDIEM_ONCE} {other:?} is neither first nor last"
                ));
            }
            None => return Err(format!("the tables have no {MERIDIEM_ONCE}")),
        };
        let apostrophes =
            class(APOSTROPHES).ok_or_else(|| format!("the tables have no {APOSTROPHES}"))?;
        if let Some(suffix) = class(POSSESSIVE_SUFFIX).filter(|suffix| {
            !suffix
                .chars()
                .next()
                .is_some_and(|c| listed_apostrophe(apostrophes, c))
        }) {
            return Err(format!(
                "{POSSESSIVE_SUFFIX} {suffix:?} opens with no apostrophe"
            ));
        }
        let elided_prefixes = class(ELIDED_PREFIXES);
        if let Some(elided) = elided_prefixes
            .into_iter()
            .flat_map(str::split_whitespace)
            .find(|elided| {
                !elided
                    .chars()
                    .last()
                    .is_some_and(|c| listed_apostrophe(apostrophes, c))
            })
        {
            return Err(format!(
                "{ELIDED_PREFIXES} entry {elided:?} ends with no apostrophe"
            ));
        }
        let row_numbers = class(NUMBERS_IN_ROWS);
        if let Some(entry) = row_numbers
            .into_iter()
            .flat_map(str::split_whitespace)
            .find(|entry| !entry.contains('.'))
        {
            return Err(format!("{NUMBERS_IN_ROWS} entry {entry:?} names no field"));
        }
        let meridiem_unsaid = class(MERIDIEM_UNSAID)
            .map(|unsaid| {
                unsaid
                    .split_once(':')
                    .ok_or_else(|| format!("{MERIDIEM_UNSAID} {unsaid:?} has no ':'"))
            })
            .transpose()?;
        let number_format = crate::number_format::NumberFormat::parse(catalogues)?;
        Ok(Linearization {
            word_separator,
            meridiem_once,
            mark_sounds: catalogues,
            silent_marks: catalogues.class_of(LINEARIZER_TABLE, SILENT_MARKS),
            compound_marks: catalogues.class_of(LINEARIZER_TABLE, COMPOUND_HYPHEN),
            written_compound_marks: catalogues.class_of(LINEARIZER_TABLE, WRITTEN_COMPOUND),
            pause_mark: catalogues.class_of(LINEARIZER_TABLE, PAUSE_MARK),
            possessive_suffix: catalogues.class_of(LINEARIZER_TABLE, POSSESSIVE_SUFFIX),
            elided_prefixes,
            apostrophes,
            row_numbers,
            meridiem_unsaid,
            number_format,
            between_digit_marks: class(refusal::BETWEEN_DIGIT_MARKS),
            unspoken_reading: class(refusal::UNSPOKEN_READING),
            backward_eras: class(BACKWARD_ERAS)
                .ok_or_else(|| format!("the tables have no {BACKWARD_ERAS}"))?,
        })
    }

    /// The tables this linearization was read from.
    pub(crate) fn tables(self) -> &'a Catalogues {
        self.mark_sounds
    }

    /// Whether `mark`, glued between `before` and the word `after`, joins
    /// them into the compound it writes: after a word written with a letter
    /// last, a mark of [`WRITTEN_COMPOUND`]; after a read span or item
    /// that says no word for the mark, one of [`COMPOUND_HYPHEN`], in a
    /// language that writes spaces between words (ja `15-ケース` keeps its
    /// pause); before a word a letter begins.
    pub(crate) fn joins(self, before: Joined<'_>, mark: &str, after: &str) -> bool {
        let marks = match before {
            Joined::Written(word) if last_base(word).is_some_and(char::is_alphabetic) => {
                self.written_compound_marks
            }
            Joined::Written(_) => None,
            Joined::Read => self
                .compound_marks
                .filter(|_| matches!(self.word_separator, WordSeparator::Space)),
        };
        first_base(after).is_some_and(char::is_alphabetic) && listed(marks, mark)
    }

    /// Whether `mark` joins a compound after a read span or item
    /// ([`COMPOUND_HYPHEN`]).
    pub(crate) fn compound_mark(self, mark: &str) -> bool {
        listed(self.compound_marks, mark)
    }

    /// Whether `label` is a top-level domain the language writes as a word
    /// too ([`crate::classify::WORD_DOMAIN`]), in capitals or not.
    fn word_domain(self, label: &str) -> bool {
        use crate::classify::{TOP_LEVEL_DOMAIN_TABLE, WORD_DOMAIN};
        let label: String = label.chars().flat_map(char::to_lowercase).collect();
        self.tables().class_of(TOP_LEVEL_DOMAIN_TABLE, &label) == Some(WORD_DOMAIN)
    }

    /// Whether a full stop written between `before` and `after` may end a
    /// sentence as well as a name (`I went home.it was late`, `corriere.it`):
    /// `after` opens with a domain the language writes as a word too
    /// ([`crate::classify::WORD_DOMAIN`]), in capitals or not, all of its letters
    /// and digits (not `home.item`), after which prose goes on
    /// ([`Linearization::prose_goes_on`]), and the token the stop ends, past the
    /// marks that open it, is no address ([`ADDRESS_SYNTAX`]: `a@firma.it`,
    /// `https://example.it`, `(www.home.it`).
    pub(crate) fn stop_may_end_sentence(
        self,
        before: &[char],
        after: &[char],
        apostrophe: &dyn Fn(usize) -> bool,
    ) -> bool {
        let end = after
            .iter()
            .position(|c| !c.is_alphanumeric())
            .unwrap_or(after.len());
        let label: String = after[..end].iter().collect();
        if !self.word_domain(&label) {
            return false;
        }
        let start = before
            .iter()
            .rposition(|c| c.is_whitespace())
            .map_or(0, |at| at + 1);
        let token: String = before[start..]
            .iter()
            .skip_while(|c| self.opens(**c))
            .flat_map(|c| c.to_lowercase())
            .collect();
        !ADDRESS_SYNTAX.marks(&token) && self.prose_goes_on(&after[end..], apostrophe(end))
    }

    /// Whether the text `rest` after a word goes on as prose, not as an
    /// address: it ends, or whitespace and then a letter or the end follow,
    /// or marks that close the word before them ([`MARK_TABLE`] `closes`:
    /// `.` `,` `?` `:` `)`) and then the end or whitespace (`home.it?`, not
    /// `example.it?q=1`, `t.me:80`). Where `rest` opens with the word's apostrophe
    /// (`apostrophe`, as the sentence's quotation marks decide it: `it's`,
    /// `it’s`), it and the letters after it are the word's own.
    fn prose_goes_on(self, mut rest: &[char], apostrophe: bool) -> bool {
        if apostrophe {
            let letters = rest[1..].iter().take_while(|c| c.is_alphabetic()).count();
            rest = &rest[1 + letters..];
        }
        let marks = rest.iter().take_while(|c| self.closes(**c)).count();
        match rest.get(marks) {
            None => true,
            Some(c) if c.is_whitespace() => {
                marks > 0
                    || rest
                        .iter()
                        .find(|c| !c.is_whitespace())
                        .is_none_or(|c| c.is_alphabetic())
            }
            Some(_) => false,
        }
    }

    /// Whether `c` is a mark that hugs the word before it ([`MARK_TABLE`]
    /// `closes`).
    pub(crate) fn closes(self, c: char) -> bool {
        self.role_of(c.encode_utf8(&mut [0; 4])) == Some(Role::Previous)
    }

    /// Whether `c` is a mark that hugs the word after it or a quotation mark
    /// ([`MARK_TABLE`] `opens`, `quotes`).
    pub(crate) fn opens(self, c: char) -> bool {
        matches!(
            self.role_of(c.encode_utf8(&mut [0; 4])),
            Some(Role::Next | Role::Between)
        )
    }

    /// Whether `mark` is one of the [`refusal::BETWEEN_DIGIT_MARKS`].
    pub(crate) fn between_digit_mark(self, mark: &str) -> bool {
        listed(self.between_digit_marks, mark)
    }

    /// [`Linearization::between_digit_mark`] of one character.
    pub(crate) fn between_digit_char(self, c: char) -> bool {
        self.between_digit_mark(c.encode_utf8(&mut [0; 4]))
    }

    /// The letters of the possessive suffix after its apostrophe, lowercased
    /// (en `s`); `None` where the grammar names no suffix or one that opens
    /// with no apostrophe.
    pub(crate) fn possessive_letters(self) -> Option<impl Iterator<Item = char> + 'a> {
        let mut letters = self.possessive_suffix?.chars();
        letters.next().filter(|c| self.apostrophe_char(*c))?;
        Some(letters.flat_map(char::to_lowercase))
    }

    /// Whether the apostrophe `mark` and the `word` glued after it write the
    /// possessive suffix, its apostrophe any apostrophe (en `'s`, `’s`).
    pub(crate) fn writes_possessive(self, mark: &str, word: &str) -> bool {
        self.apostrophe(mark)
            && self
                .possessive_letters()
                .is_some_and(|letters| letters.eq(word.chars().flat_map(char::to_lowercase)))
    }

    /// Whether `word` and the apostrophe after it write one of the language's
    /// elided words ([`ELIDED_PREFIXES`]), letters compared lowercased and
    /// the apostrophe any apostrophe (fr `L` before `'OTAN`).
    pub(crate) fn elided_prefix(self, word: &str) -> bool {
        self.elided_prefixes
            .into_iter()
            .flat_map(str::split_whitespace)
            .any(|elided| {
                let mut letters: Vec<char> = elided.chars().collect();
                letters.pop();
                letters
                    .iter()
                    .flat_map(|c| c.to_lowercase())
                    .eq(word.chars().flat_map(char::to_lowercase))
            })
    }

    /// Whether `c` is a mark that quotes, facing neither way: it opens a
    /// quotation and closes one ([`MARK_TABLE`] `quotes`, en `"` `'`).
    pub(crate) fn quotes(self, c: char) -> bool {
        self.role_of(c.encode_utf8(&mut [0; 4])) == Some(Role::Between)
    }

    /// Whether `c` is an apostrophe ([`APOSTROPHES`]).
    pub(crate) fn apostrophe_char(self, c: char) -> bool {
        listed_apostrophe(self.apostrophes, c)
    }

    /// Whether `mark` is an apostrophe ([`APOSTROPHES`]), which between two
    /// letters joins the word before it to the one after, written as typed
    /// (`IV’s` "the fourth’s").
    pub(crate) fn apostrophe(self, mark: &str) -> bool {
        let mut chars = mark.chars();
        chars.next().is_some_and(|c| self.apostrophe_char(c)) && chars.next().is_none()
    }

    /// The eras whose years count backward ([`BACKWARD_ERAS`]).
    pub fn backward_eras(self) -> impl Iterator<Item = &'a str> {
        self.backward_eras.split_whitespace()
    }

    /// Whether the grammar parts numbers in a row ([`NUMBERS_IN_ROWS`]).
    pub(crate) fn parts_rows(self) -> bool {
        self.row_numbers.is_some()
    }

    /// Whether `node` is a bare number of a row ([`NUMBERS_IN_ROWS`]): of a
    /// type the row names, writing the first field the row names for it and
    /// no field the row does not name.
    pub(crate) fn row_number(self, node: &night_heron_structure::node::Node) -> bool {
        let type_name = node.type_name();
        let mut kinds = self
            .row_numbers
            .into_iter()
            .flat_map(|entries| entries.split(' '))
            .filter_map(|entry| entry.split_once('.'))
            .filter(|(kind, _)| *kind == type_name)
            .peekable();
        if kinds.peek().is_none() {
            return false;
        }
        let wire = night_heron_structure::marshal::to_quark(node);
        let written: Vec<&str> = wire
            .members
            .iter()
            .filter(|member| matches!(member, night_heron_quark::Member::Field { .. }))
            .map(|member| member.name())
            .collect();
        kinds.any(|(_, fields)| {
            let named: Vec<&str> = fields.split('+').collect();
            written.contains(&named[0]) && written.iter().all(|name| named.contains(name))
        })
    }

    /// Whether the grammar leaves `mark` silent ([`SILENT_MARKS`]).
    pub(super) fn silences(self, mark: &str) -> bool {
        listed(self.silent_marks, mark)
    }

    /// What a mark of the [`MARK_SOUND_TABLE`], or one the grammar leaves
    /// silent ([`SILENT_MARKS`]), sounds in the language (`None`: silent);
    /// `None` for any other mark, said as written.
    pub(super) fn mark_sound(self, mark: &str) -> Option<Option<&'a str>> {
        if self.silences(mark) {
            return Some(None);
        }
        self.mark_sounds
            .class_of(MARK_SOUND_TABLE, mark)
            .map(|sound| Some(sound).filter(|sound| !sound.is_empty()))
    }

    /// How `piece`, a mark or a mark's sound, attaches to the words around
    /// it ([`MARK_TABLE`]); `None` for a word, or a mark that attaches to
    /// nothing.
    pub(super) fn role_of(self, piece: &str) -> Option<Role> {
        self.mark_sounds
            .class_of(MARK_TABLE, piece)
            .and_then(Role::parse)
    }

    /// Whether `mark`, which a word's reading consumed, may be the sentence's
    /// as well: not a full stop in a language that ends its sentences with
    /// another mark (ja `。`, so `St.` keeps its own), as the sound of a line
    /// break says.
    pub(super) fn shares_stop(self, mark: &str) -> bool {
        let stop = self.mark_sound(LINE_BREAK).flatten();
        !full_stop(mark) || stop.is_none_or(|stop| stop == mark)
    }

    /// The pause, the sound of the [`PAUSE_MARK`] (en ",", ja "、"); `None`
    /// where the grammar names no pause mark or leaves it silent.
    pub(crate) fn pause(self) -> Option<&'a str> {
        self.pause_mark
            .and_then(|mark| self.mark_sound(mark))
            .flatten()
    }

    /// The separator between a word ending `before` and one starting `after`:
    /// in a script written without spaces, a space between two words of a
    /// script written with them, but none where `cut` says the reading cut one
    /// word there or where the written text has them together
    /// (`written_apart` false: `(;^ω^)` "(;ω)", never "(; ω)").
    pub(super) fn separator(
        self,
        before: &str,
        after: &str,
        written_apart: bool,
        cut: impl Fn() -> bool,
    ) -> &'static str {
        let spaced_word = |c: Option<char>| c.is_some_and(spaced_word_char);
        let latin = || {
            let last = last_base(before);
            spaced_word(first_base(after))
                && (spaced_word(last)
                    || last.is_some_and(|c| {
                        spaced_mark(c)
                            && self.role_of(c.encode_utf8(&mut [0; 4])) == Some(Role::Previous)
                    }))
        };
        match self.word_separator {
            WordSeparator::Space => " ",
            WordSeparator::None if written_apart && latin() && !cut() => " ",
            WordSeparator::None => "",
        }
    }

    /// Words joined by this linearization's separator; a word that is a
    /// mark's sound attaches as prose does: the pause comma a
    /// mark inside a region reads as hugs the word before it ("third,
    /// sixty-six"). A quotation mark is spaced from both words.
    pub fn join<'w>(self, words: impl IntoIterator<Item = &'w str>) -> String {
        self.join_pieces(words, "", |_, _| false)
    }

    /// [`Linearization::join`] of the words a region `written` says, with no
    /// space where `cut` says two pieces of the reading part one word. A
    /// quotation mark is glued to the sides its next occurrence in `written`
    /// is glued to ([`written_glue`]).
    pub(super) fn join_pieces<'w>(
        self,
        words: impl IntoIterator<Item = &'w str>,
        written: &str,
        cut: impl Fn(&str, &str) -> bool,
    ) -> String {
        let written: Vec<char> = written.chars().collect();
        // Where the next quotation mark is looked for in `written`.
        let mut from = 0;
        let mut out = String::new();
        let mut attachment = Attachment::default();
        for word in words {
            let role = self.role_of(word);
            let glue = (role == Some(Role::Between)).then(|| {
                let mut chars = word.chars();
                let found = chars
                    .next()
                    .filter(|_| chars.next().is_none())
                    .and_then(|mark| written[from..].iter().position(|c| *c == mark));
                found.map_or((false, false), |at| {
                    from += at + 1;
                    written_glue(&written, from - 1)
                })
            });
            let attach = attachment.attaches(Roles::of(role), glue);
            if !out.is_empty() && !attach {
                let separator = self.separator(&out, word, true, || cut(&out, word));
                out.push_str(separator);
            }
            out.push_str(word);
        }
        out
    }
}

/// Whether the character at `at` of `written` is glued to the character
/// before it and to the one after it: neither is whitespace or the text's
/// edge.
pub(super) fn written_glue(written: &[char], at: usize) -> (bool, bool) {
    // Whitespace as the classifier reads it ([`crate::whitespace::folded_to`]).
    let glued = |c: Option<&char>| {
        c.is_some_and(|c| !c.is_whitespace() && crate::whitespace::folded_to(*c) != Some(' '))
    };
    (
        glued(at.checked_sub(1).and_then(|before| written.get(before))),
        glued(written.get(at + 1)),
    )
}

/// How the pieces of a sentence attach as they are put together.
#[derive(Default)]
pub(super) struct Attachment {
    /// The piece before attaches to the next one.
    pub(super) next: bool,
}

impl Attachment {
    /// Whether a piece of `roles` (none: a word) attaches to the piece
    /// before it, then what it asks of the next; a quotation mark hugs the
    /// sides `glue` names (glued to the piece before it, to the one after),
    /// as it is written.
    pub(super) fn attaches(&mut self, roles: Roles, glue: Option<(bool, bool)>) -> bool {
        let (previous, next) = match glue {
            Some(glue) if roles.quotes() => glue,
            _ => (
                roles.leading == Some(Role::Previous),
                roles.trailing == Some(Role::Next),
            ),
        };
        let attach = self.next || previous;
        self.next = next;
        attach
    }
}

#[cfg(test)]
mod tests;
