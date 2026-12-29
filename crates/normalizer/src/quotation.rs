//! The quotation marks and apostrophes of a sentence, decided once.
//!
//! A quotation mark that faces neither way (`"`, `'`: the language's
//! [`crate::normalize::MARK_TABLE`] says it `quotes`) may open or close a
//! quotation, and `'` is the apostrophe too, so what each one does is read
//! from what it is written
//! between ([`QuoteSides`]) and from the marks around it: an apostrophe inside
//! a word (`it's`, `rock'n'roll`), a mark that opens a quotation and the one
//! that closes it (`'Dr. Patel will see you now.'`, `"hello"`), or a mark no
//! other pairs with (`the students'`, `'90s`, `55"`). [`Quotations`] is that
//! decision for a sentence: a quotation's text reads as if unquoted, an
//! apostrophe of a word stays with its word, and every quotation mark is
//! written as the text writes it, spaced as it is there.

use night_heron_structure::digits::is_decimal_digit;
use night_heron_structure::envelope::{CodepointRange, MarkRole};

use crate::letters::base_of;
use crate::normalize::Linearization;

/// What a quotation mark or an apostrophe does in its sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quote {
    /// An apostrophe inside a word: a letter on each side (`it's`, `II's`).
    Apostrophe,
    /// An apostrophe that writes the possessive suffix after something other
    /// than a letter (`R.J.'s`, `1990's`).
    Possessive,
    /// It opens a quotation a later mark closes.
    Opens,
    /// It closes the quotation an earlier mark opened.
    Closes,
    /// No mark pairs with it.
    Unpaired,
}

/// What the apostrophe at `at` of `sentence` is to its word, decided from
/// what it is written between alone: [`Quote::Apostrophe`] between two
/// letters past their marks, [`Quote::Possessive`] glued after something
/// else before the letters of the possessive suffix (`R.J.'s`, `1990's`);
/// `None` for a character that is neither, which a quotation's pairing
/// decides ([`Quotations::of`]).
fn word_apostrophe(
    sentence: &[char],
    at: usize,
    linearization: Linearization<'_>,
) -> Option<Quote> {
    let c = *sentence.get(at)?;
    if !linearization.apostrophe_char(c) {
        return None;
    }
    let sides = QuoteSides::of(sentence, CodepointRange::new(at, at + 1), linearization);
    if sides.inside_word {
        return Some(Quote::Apostrophe);
    }
    let glued = sentence[..at].last().is_some_and(|c| !c.is_whitespace());
    (glued && before_possessive(sentence, at, linearization)).then_some(Quote::Possessive)
}

/// Whether the apostrophe at `at` is followed by the letters of the
/// language's possessive suffix alone (`IV's`, `1990's`; not `L'Oreal`).
fn before_possessive(sentence: &[char], at: usize, linearization: Linearization<'_>) -> bool {
    let suffix: String = sentence[at + 1..]
        .iter()
        .take_while(|c| c.is_alphabetic())
        .collect();
    linearization.writes_possessive(sentence[at].encode_utf8(&mut [0; 4]), &suffix)
}

impl Quote {
    /// Whether the mark is an apostrophe of a word ([`Quote::Apostrophe`],
    /// [`Quote::Possessive`]), no quotation mark.
    fn is_apostrophe(self) -> bool {
        matches!(self, Quote::Apostrophe | Quote::Possessive)
    }
}

/// What a quotation mark is written between, in the sentence.
#[derive(Debug, Clone, Copy)]
struct QuoteSides {
    /// It may open a quotation: nothing, whitespace or a mark that opens
    /// ([`Linearization::opens`]: `(`, `“`, `"`) is just before it and
    /// something other than whitespace or a mark that closes just after it
    /// (`␣"Hello`, `("Hello`), or other punctuation is just before it and a
    /// letter or digit just after it (`#"Title`, `said:"hi`).
    opens: bool,
    /// It may close one: something other than whitespace or a mark that
    /// opens is just before it and it does not open (`hi"`, `Why?",`,
    /// `12"`), or a space is before it and a mark that closes or the end
    /// after it (`2006 ";`). An apostrophe between letters (`it's`) does
    /// neither.
    closes: bool,
    /// A digit is just before it: as a closer it may also be an inch or foot
    /// sign (`55"`, `6'`).
    after_digit: bool,
    /// A digit is just after it: as an apostrophe it may elide a number's
    /// first digits (`'90s`, `'07`).
    before_digit: bool,
    /// A letter is on each side: an apostrophe inside a word (`it's`,
    /// `II's`).
    inside_word: bool,
}

impl QuoteSides {
    /// The sides of the mark written at `range` of `sentence`, its marks
    /// those of `linearization`'s language; what a word boundary passes over
    /// goes with the character it follows (`cafe\u{301}'s`, `don\u{ad}'t`).
    fn of(sentence: &[char], range: CodepointRange, linearization: Linearization<'_>) -> Self {
        let before = base_of(sentence[..range.start].iter().rev().copied());
        let after = base_of(sentence[range.end..].iter().copied());
        let after_opening =
            before.is_none_or(|before| before.is_whitespace() || linearization.opens(before));
        let inside_word =
            before.is_some_and(char::is_alphabetic) && after.is_some_and(char::is_alphabetic);
        // After other punctuation a mark opens before a letter or digit
        // (`#"Title"`, `said:"hi"`) and closes otherwise (`?",`, `.")`).
        let after_punctuation =
            !after_opening && before.is_some_and(|before| !before.is_alphanumeric());
        // After a space a mark before a mark that closes
        // ([`Linearization::closes`]) or the end closes (`"Act, 2006 ";`): no
        // quotation opens on a comma. A full stop may open what it quotes
        // (`John 2:5 "... do what`).
        let before_closing = after.is_none_or(|after| {
            linearization.closes(after)
                && !crate::normalize::full_stop(after.encode_utf8(&mut [0; 4]))
        });
        let opens = !inside_word
            && if after_opening {
                after.is_some_and(|after| !after.is_whitespace()) && !before_closing
            } else {
                after_punctuation && after.is_some_and(char::is_alphanumeric)
            };
        let spaced_closer = before.is_some_and(char::is_whitespace) && before_closing;
        QuoteSides {
            opens,
            closes: !inside_word && (!after_opening || spaced_closer) && !opens,
            after_digit: before.is_some_and(char::is_numeric),
            before_digit: after.is_some_and(char::is_numeric),
            inside_word,
        }
    }

    /// Spaced on both sides, neither opening nor closing by its sides: it
    /// closes an open quotation and opens one otherwise (`say " hi " now`).
    fn spaced(self) -> bool {
        !self.opens && !self.closes && !self.inside_word
    }
}

/// What every straight quotation mark and apostrophe of a sentence does,
/// by code point.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Quotations {
    /// Each mark's code point, its character and what it does, in order.
    marks: Vec<(usize, char, Quote)>,
    /// The code points of the marks of each quotation set apart from what
    /// is around it: whitespace, the text's edge or a mark that opens before
    /// it, and whitespace, the edge or a mark that closes after it
    /// (`'Dr. Patel …'`; not `"y"/3`, whose closing mark is glued to the
    /// slash), which the classifier reads as spaces ([`Self::take_paired`]).
    apart: Vec<usize>,
    /// The code points of the word apostrophes before the language's
    /// possessive suffix ([`Self::before_possessive`]).
    possessive: Vec<usize>,
    /// Each quotation whose marks face each other and can be nothing but
    /// quotation marks (`“…”`, not `"…"` or `‘…’`, whose `’` is an
    /// apostrophe too), from its opening mark to its closing mark, both
    /// included, by its start ([`Self::unambiguous`]).
    unambiguous: Vec<CodepointRange>,
}

impl Quotations {
    /// The quotations of `sentence` as `linearization`'s language writes
    /// them: its marks that quote ([`Linearization::quotes`]) and its
    /// apostrophes ([`Linearization::apostrophe_char`]).
    ///
    /// An apostrophe between two letters, or glued after a word or a mark
    /// before the letters of the possessive suffix (`R.J.'s`), is an
    /// apostrophe.
    /// A facing quotation mark that closes (`”`) pairs with the nearest
    /// open one that opens (`“`): `“Catch 22”` is one quotation, while
    /// `55” wide` and `5’10”` hold none.
    /// A quoting mark that may open ([`QuoteSides`]) is closed by one of the
    /// same marks that may close, before the next that may open: the first
    /// glued after a character that is not a digit, or else the first glued
    /// after a digit, which may be an inch or foot sign; an apostrophe before
    /// a digit (`'90s`) is closed by no mark after a digit. A mark spaced on
    /// both sides opens where none is open and closes one otherwise. So `"I
    /// am 5'6" tall," she said` closes after `tall,`, `The "Top 10" list is
    /// 55" wide` after `10`, `In the '90s we built a 6' fence` nowhere, and
    /// `She said, 'Dr. Patel will see you now.'` after `now.`.
    pub(crate) fn of(sentence: &[char], linearization: Linearization<'_>) -> Self {
        let quotes = |c: char| linearization.quotes(c);
        let apostrophe = |c: char| linearization.apostrophe_char(c);
        let mut marks: Vec<(usize, char, Quote)> = Vec::new();
        // The marks of each quotation, by index into `marks`.
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        // The pairs the facing rule matches, by index into `marks`.
        let mut facing_pairs: Vec<(usize, usize)> = Vec::new();
        let sides_at =
            |at: usize| QuoteSides::of(sentence, CodepointRange::new(at, at + 1), linearization);
        // A quotation mark that faces one way: it opens ([`Linearization::opens`])
        // or closes ([`Linearization::closes`]) by the language's marks, and
        // Unicode calls it a quotation mark (`“` `”`, `‘` `’`, de `„` `“`).
        let facing = |c: char| {
            !quotes(c)
                && (linearization.opens(c) || linearization.closes(c))
                && is_quotation_mark(c)
        };
        for (at, &c) in sentence.iter().enumerate() {
            if !quotes(c) && !apostrophe(c) && !facing(c) {
                continue;
            }
            // A straight quotation mark is paired below, unpaired until then.
            let decided = word_apostrophe(sentence, at, linearization).unwrap_or(Quote::Unpaired);
            marks.push((at, c, decided));
        }
        // Pair each quoting mark with the same mark.
        let kinds: Vec<char> = {
            let mut kinds: Vec<char> = marks
                .iter()
                .map(|(_, c, _)| *c)
                .filter(|c| quotes(*c))
                .collect();
            kinds.sort_unstable();
            kinds.dedup();
            kinds
        };
        for kind in kinds {
            let of_kind: Vec<usize> = (0..marks.len())
                .filter(|&index| marks[index].1 == kind && !marks[index].2.is_apostrophe())
                .collect();
            // The open mark, whether an apostrophe before a digit opened it, and
            // the marks that may close it, each with whether a digit is before
            // it.
            type OpenQuote = (usize, bool, Vec<(usize, bool)>);
            let mut open: Option<OpenQuote> = None;
            // Whether the marks at code points `from` and `to` quote one number
            // and nothing else (`'5'`, `'1,000.5'`): its digits with the
            // language's decimal and group marks, and after the closer the end,
            // whitespace or a mark that closes, so no digit or unit goes on
            // (`5'10"`, `'90s`).
            let quotes_a_number = |from: usize, to: usize| {
                let digit = |c: &char| is_decimal_digit(*c);
                let format = linearization.number_format;
                let inside = &sentence[from + 1..to];
                let ends = sentence
                    .get(to + 1)
                    .is_none_or(|after| after.is_whitespace() || linearization.closes(*after));
                ends && inside.first().is_some_and(digit)
                    && inside.last().is_some_and(digit)
                    && inside.iter().all(|c| digit(c) || format.holds(*c))
            };
            let close = |open: Option<OpenQuote>,
                         marks: &mut Vec<(usize, char, Quote)>,
                         pairs: &mut Vec<(usize, usize)>| {
                let Some((opener, digit_led, closers)) = open else {
                    return;
                };
                let closer = closers
                    .iter()
                    .find(|(_, after_digit)| !after_digit)
                    .or_else(|| {
                        closers.first().filter(|(closer, _)| {
                            !digit_led || quotes_a_number(marks[opener].0, marks[*closer].0)
                        })
                    });
                if let Some(&(closer, _)) = closer {
                    marks[opener].2 = Quote::Opens;
                    marks[closer].2 = Quote::Closes;
                    pairs.push((opener, closer));
                }
            };
            for index in of_kind {
                let sides = sides_at(marks[index].0);
                let opens = sides.opens || (sides.spaced() && open.is_none());
                let closes = sides.closes || (sides.spaced() && open.is_some());
                if opens {
                    close(open.take(), &mut marks, &mut pairs);
                    let digit_led = sides.before_digit && apostrophe(kind);
                    open = Some((index, digit_led, Vec::new()));
                } else if closes {
                    if let Some((_, _, closers)) = open.as_mut() {
                        closers.push((index, sides.after_digit));
                    }
                    // Spaced on both sides, it closes the quotation it may close, and
                    // the next such mark opens one.
                    if sides.spaced() {
                        close(open.take(), &mut marks, &mut pairs);
                    }
                }
            }
            close(open.take(), &mut marks, &mut pairs);
        }
        // Each facing mark that closes pairs with the nearest open one that
        // opens, nested quotations inside out (`“He said ‘hi’ twice”`); one
        // with none open is unpaired (`55” wide`, `5’10”`). A closing mark
        // that may be an apostrophe too (en `’`) closes nothing where its sides
        // cannot close (`‘the ’90s’`, `“’Twas”`), nor where the closing marks
        // after it that are no apostrophe and close no quotation opened after
        // it are as many as the quotations open, so it never takes a
        // quotation another mark closes (`“My students’ score was 22”`), while
        // `He said ‘fine’ and “ok”` pairs both.
        let closing = |index: usize| {
            let (_, c, quote) = marks[index];
            quote == Quote::Unpaired && facing(c) && linearization.closes(c)
        };
        let opening = |index: usize| {
            let (_, c, quote) = marks[index];
            quote == Quote::Unpaired && facing(c) && !linearization.closes(c)
        };
        // How many closing marks that are no apostrophe follow each mark and
        // close no quotation that opens after it: read from the end, each such
        // mark waits for an opener, and an opener takes one that waits.
        let mut plain_closers_after = vec![0usize; marks.len()];
        let mut waiting = 0usize;
        for index in (0..marks.len()).rev() {
            plain_closers_after[index] = waiting;
            if closing(index) && !apostrophe(marks[index].1) {
                waiting += 1;
            } else if opening(index) {
                waiting = waiting.saturating_sub(1);
            }
        }
        let mut opened: Vec<usize> = Vec::new();
        for index in 0..marks.len() {
            let (at, c, quote) = marks[index];
            if quote != Quote::Unpaired || !facing(c) {
                continue;
            }
            if linearization.closes(c) {
                if apostrophe(c)
                    && (!sides_at(at).closes || plain_closers_after[index] >= opened.len())
                {
                    continue;
                }
                if let Some(opener) = opened.pop() {
                    marks[opener].2 = Quote::Opens;
                    marks[index].2 = Quote::Closes;
                    pairs.push((opener, index));
                    facing_pairs.push((opener, index));
                }
            } else {
                opened.push(index);
            }
        }
        // A quotation set apart from what is around it is read as if unquoted;
        // one glued to a word or a symbol outside it keeps its marks there.
        let outside_opens = |at: usize| {
            at.checked_sub(1)
                .and_then(|before| sentence.get(before))
                .is_none_or(|c| c.is_whitespace() || linearization.opens(*c))
        };
        let outside_closes = |at: usize| {
            sentence
                .get(at + 1)
                .is_none_or(|c| c.is_whitespace() || linearization.closes(*c))
        };
        let mut apart: Vec<usize> = pairs
            .iter()
            .map(|&(opener, closer)| (marks[opener].0, marks[closer].0))
            .filter(|&(opener, closer)| outside_opens(opener) && outside_closes(closer))
            .flat_map(|(opener, closer)| [opener, closer])
            .collect();
        apart.sort_unstable();
        let possessive = marks
            .iter()
            .filter(|(at, _, quote)| {
                quote.is_apostrophe() && before_possessive(sentence, *at, linearization)
            })
            .map(|(at, ..)| *at)
            .collect();
        let mut unambiguous: Vec<CodepointRange> = facing_pairs
            .iter()
            .filter(|&&(opener, closer)| {
                !apostrophe(marks[opener].1) && !apostrophe(marks[closer].1)
            })
            .map(|&(opener, closer)| CodepointRange::new(marks[opener].0, marks[closer].0 + 1))
            .collect();
        unambiguous.sort_unstable_by_key(|range| (range.start, range.end));
        Quotations {
            marks,
            apart,
            possessive,
            unambiguous,
        }
    }

    /// Each quotation whose marks face each other and can be nothing but
    /// quotation marks, from its opening mark to its closing mark, both
    /// included, by its start: `“It ended. We left.”` is one, while a
    /// straight mark (`"`, `'`), which may close as an inch or a foot sign
    /// (`55"`), and a mark that may be an apostrophe (`’`) pair no such
    /// quotation.
    pub(crate) fn unambiguous(&self) -> &[CodepointRange] {
        &self.unambiguous
    }

    /// What the mark at code point `at` does, if one is there.
    fn at(&self, at: usize) -> Option<Quote> {
        self.marks
            .binary_search_by_key(&at, |(position, ..)| *position)
            .ok()
            .map(|index| self.marks[index].2)
    }

    /// What the mark at code point `at` is among the sentence's quotation
    /// marks and apostrophes, where it is a word's apostrophe or a quotation
    /// mark that opens or closes a quotation.
    pub(crate) fn role(&self, at: usize) -> Option<MarkRole> {
        match self.at(at)? {
            Quote::Apostrophe | Quote::Possessive => Some(MarkRole::Apostrophe),
            Quote::Opens => Some(MarkRole::OpensQuotation),
            Quote::Closes => Some(MarkRole::ClosesQuotation),
            Quote::Unpaired => None,
        }
    }

    /// Whether the mark at code point `at` is an apostrophe between two
    /// letters of its word ([`Quote::Apostrophe`]), a letter of the word.
    pub(crate) fn in_word(&self, at: usize) -> bool {
        self.at(at) == Some(Quote::Apostrophe)
    }

    /// Whether the mark at code point `at` is a word's apostrophe before the
    /// language's possessive suffix (`IV's`, `R.J.'s`; not `L'Oreal`).
    pub(crate) fn before_possessive(&self, at: usize) -> bool {
        self.possessive.binary_search(&at).is_ok()
    }

    /// Takes the marks of each quotation set apart ([`Self::apart`]) out of
    /// `sentence`, a space in its place, so that what it quotes is read as if
    /// unquoted (`'Dr. Patel …'` reads `Dr.` at a word's start); returns them,
    /// by code point, with the mark. A mark `sentence` no longer holds (a
    /// directive's, masked to a space) is left.
    pub(crate) fn take_paired(&self, sentence: &mut [char]) -> Vec<(usize, char)> {
        let mut taken = Vec::new();
        for &(at, mark, quote) in &self.marks {
            if matches!(quote, Quote::Opens | Quote::Closes)
                && self.apart.binary_search(&at).is_ok()
                && sentence[at] == mark
            {
                sentence[at] = ' ';
                taken.push((at, mark));
            }
        }
        taken
    }
}

/// Whether Unicode calls `character` a quotation mark (Quotation_Mark:
/// `"` `'` `“` `”` `‘` `’` `«` `»`, de `„`).
pub(crate) fn is_quotation_mark(character: char) -> bool {
    static QUOTATION_MARK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^\p{Quotation_Mark}$").expect("a valid class")
    });
    QUOTATION_MARK.is_match(character.encode_utf8(&mut [0; 4]))
}

#[cfg(test)]
mod tests;
