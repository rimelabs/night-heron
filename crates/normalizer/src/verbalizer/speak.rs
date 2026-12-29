//! Typed node to spoken words through the verbalizer FST.

use night_heron_quark as quark;
use night_heron_structure::envelope::{MarkRole, UnverbalizableReason};
use night_heron_structure::marshal::to_quark;
use night_heron_structure::node::{Core, Node, Text};

use crate::letters::render;
use crate::normalize::{Joined, Linearization};
use crate::verbalizer::Verbalizer;

/// Verbalize one node, its spelled letters joined. A
/// `Sequence` is verbalized item by item and a plain `Text{words}` is copied
/// (the classifier never emits spoken words, so the runtime owns the copy),
/// each only when nothing is attached to it; everything else, attachments
/// included, is serialized in the `ORDER` and composed with the verbalizer.
/// Failure is a reason, never a written form.
pub fn verbalize(verbalizer: &Verbalizer, node: &Node) -> Result<String, UnverbalizableReason> {
    let linearization = Linearization::of(verbalizer.catalogues());
    Ok(render(
        &verbalize_marked(verbalizer, linearization, node)?,
        verbalizer.catalogues(),
    ))
}

/// [`verbalize`]'s words with the verbalizer's letter marks
/// ([`crate::letters`]) still in them, the verbalizer's tables read as
/// `linearization`.
pub(crate) fn verbalize_marked(
    verbalizer: &Verbalizer,
    linearization: Linearization<'_>,
    node: &Node,
) -> Result<String, UnverbalizableReason> {
    match &node.core {
        Core::Unknown(raw) => Err(UnverbalizableReason::UnknownType {
            name: raw.type_name.clone(),
        }),
        Core::Sequence(sequence) if node.attachments.is_empty() => {
            let mut words: Vec<String> = Vec::new();
            // A mark that joined the previous word to the next.
            let mut joined = false;
            // Where the grammar names a pause mark, a mark that closes a group
            // (Unicode Pe) between two spoken items ends the group it closes, so
            // the pause leads the next one (`(1) 2` "one, two"); ending the
            // Sequence, or before a mark that joins the word before it to the
            // next (`(4)'s` "four's"), it says nothing.
            let mut paused = false;
            let written = |at: Option<usize>| writes(at.and_then(|at| sequence.items.get(at)));
            for (index, item) in sequence.items.iter().enumerate() {
                let spoken = verbalize_marked(verbalizer, linearization, item)?;
                // A mark the item wraps with no reading of its own.
                let mark = match &item.core {
                    Core::Text(text) if text.words.is_none() && text.reading.is_none() => {
                        text.symbol.as_deref()
                    }
                    _ => None,
                };
                // A mark the classifier decided something of ([`MarkRole`]) is
                // written as written where it decided, and the verbalizer decides
                // nothing again: a stop that may end the sentence and a closing
                // quotation mark onto the word before it, the word after apart; a
                // word's apostrophe onto the word before it, the word after joined
                // (`AT&T` `'` `s` "A-T and T's", `IV` `’` `s` "the fourth’s"); an
                // opening quotation mark before the word after it. Written so, the
                // mark ends no group: a closing bracket's pause is not said
                // (`(home)` `.` `it` "home. it", `(4)'s` "four's").
                if let Core::Text(Text {
                    role: Some(role),
                    symbol: Some(mark),
                    ..
                }) = &item.core
                {
                    paused = false;
                    match (role, words.last_mut()) {
                        (MarkRole::OpensQuotation, _) | (_, None) => {
                            words.push(mark.clone());
                            joined = *role == MarkRole::OpensQuotation;
                        }
                        (_, Some(previous)) => {
                            previous.push_str(mark);
                            joined = *role == MarkRole::Apostrophe;
                        }
                    }
                    continue;
                }
                // A mark that joins a compound between an item and a word stays
                // inside the word it writes, as the sentence joins one between a
                // region and a word (`hand` `-` `colored` "hand-colored", `1/2`
                // `-` `price` "one half-price").
                let before = written(index.checked_sub(1));
                let after = written(Some(index + 1)).word();
                let compound = || {
                    mark.filter(|mark| {
                        after.is_some_and(|after| linearization.joins(before, mark, after))
                    })
                };
                // Written onto the word before it, the mark ends no group: a closing
                // bracket's pause is not said.
                if let (Some(mark), Some(previous)) = (compound(), words.last_mut()) {
                    previous.push_str(mark);
                    joined = true;
                    paused = false;
                    continue;
                }
                // A mark that ends a sentence, wrapped between two structures, is
                // the pause as well, which the sentence says between two regions
                // (`10:5-6.11-14` "ten five to six, eleven to fourteen").
                // A number with a decimal fraction is no such structure: the mark
                // beside it is one of a numeral's points (`$3.17.9`, `3.1.0b`).
                let structure = |at: Option<usize>| {
                    at.and_then(|at| sequence.items.get(at))
                        .is_some_and(|item| match &item.core {
                            Core::Text(_) => false,
                            Core::Quantity(quantity) => quantity.decimal_tail.is_none(),
                            _ => true,
                        })
                };
                let between_structures = mark.is_some_and(crate::normalize::ends_sentence)
                    && structure(index.checked_sub(1))
                    && structure(Some(index + 1));
                if (between_structures || mark.is_some_and(crate::normalize::closing_bracket))
                    && linearization.pause().is_some()
                    && !words.is_empty()
                {
                    paused = true;
                    continue;
                }
                // A bare number of a row (`numbers_in_rows`) right after another
                // is the pause too (`2008 2007` "two thousand eight, two thousand
                // seven").
                if linearization.parts_rows()
                    && linearization.row_number(item)
                    && index
                        .checked_sub(1)
                        .and_then(|at| sequence.items.get(at))
                        .is_some_and(|item| linearization.row_number(item))
                {
                    paused = true;
                }
                if paused && !spoken.is_empty() {
                    let pause = linearization.pause();
                    if let Some(pause) = pause.filter(|pause| !spoken.starts_with(pause)) {
                        words.push(pause.to_string());
                    }
                    paused = false;
                }
                // A silent item (a wrapped mark reading to nothing) contributes
                // no word, so the join holds no double space; the sentence path
                // splits this string into words and joins them again, which is
                // where a pause or a mark's sound attaches to the word before it.
                if spoken.is_empty() {
                    continue;
                }
                match words.last_mut().filter(|_| joined) {
                    Some(previous) => previous.push_str(&spoken),
                    None => words.push(spoken),
                }
                joined = false;
            }
            Ok(words.join(" "))
        }
        Core::Text(text) if text.words.is_some() && node.attachments.is_empty() => {
            Ok(text.words.clone().unwrap_or_default())
        }
        _ => verbalize_through_fst(verbalizer, linearization, node),
    }
}

/// The verbalizer's input for a node: the spoken form
/// ([`crate::distribution::spoken_form`] — meridiem said once, an
/// abbreviated end as the language says it), `to_quark` (a shared unit/magnitude
/// factored per `unit_once`), the `ORDER` applied, the derived fields
/// looked up, serialized with the verbalizer's symbol table.
pub fn verbalizer_input(
    verbalizer: &Verbalizer,
    node: &Node,
) -> Result<Vec<i32>, UnverbalizableReason> {
    input_labels(verbalizer, Linearization::of(verbalizer.catalogues()), node)
}

/// [`verbalizer_input`], the verbalizer's tables read as `linearization`.
fn input_labels(
    verbalizer: &Verbalizer,
    linearization: Linearization<'_>,
    node: &Node,
) -> Result<Vec<i32>, UnverbalizableReason> {
    let type_name = node.type_name().to_string();
    let mut wire = to_quark(&crate::distribution::spoken_form(node, linearization));
    if let Some(unit) =
        night_heron_structure::catalogue::unknown_unit(&wire, verbalizer.catalogues())
    {
        return Err(UnverbalizableReason::Marshal {
            message: format!("the unit catalogue has no unit {unit:?}"),
        });
    }
    let derive = |node: &quark::Node| {
        night_heron_structure::catalogue::derived_fields(node, verbalizer.catalogues())
    };
    verbalizer
        .order
        .apply(&mut wire, &derive)
        .map_err(|no_reader| UnverbalizableReason::NoReader {
            type_name: no_reader.type_name,
            shape: no_reader.shape,
        })?;
    let labels =
        quark::serialize_node(&wire, &verbalizer.symbols).map_err(|error| match error {
            quark::Error::UnknownName { name } => UnverbalizableReason::NoReader {
                type_name: type_name.clone(),
                shape: format!("symbol {name} is not in the verbalizer's table"),
            },
            other => UnverbalizableReason::Marshal {
                message: other.to_string(),
            },
        })?;
    Ok(labels.into_iter().map(|label| label as i32).collect())
}

fn verbalize_through_fst(
    verbalizer: &Verbalizer,
    linearization: Linearization<'_>,
    node: &Node,
) -> Result<String, UnverbalizableReason> {
    let type_name = node.type_name().to_string();
    let labels = input_labels(verbalizer, linearization, node)?;
    let path = verbalizer
        .transducer
        .best_path(&labels)
        .map_err(|error| UnverbalizableReason::Marshal {
            message: error.to_string(),
        })?
        .ok_or_else(|| UnverbalizableReason::NoPath {
            type_name: type_name.clone(),
        })?;
    path_words(verbalizer, &path, &type_name)
}

/// The words a verbalizer path says, held words expanded, one space
/// between two; bytes that are not UTF-8 are a reason, never a replacement
/// character.
fn path_words(
    verbalizer: &Verbalizer,
    path: &crate::backend::Path,
    type_name: &str,
) -> Result<String, UnverbalizableReason> {
    let bytes = path
        .output_bytes()
        .map_err(|label| UnverbalizableReason::Marshal {
            message: format!("the verbalizer emitted the non-byte label {label}"),
        })?;
    let bytes = expand_held_words(verbalizer.held_words.as_deref(), &bytes, type_name)?;
    let spoken = String::from_utf8(bytes).map_err(|_| UnverbalizableReason::Marshal {
        message: format!("the verbalizer of {type_name} said bytes that are not UTF-8"),
    })?;
    Ok(spoken.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Two path weights closer than this tie: the weights a transducer's float
/// arithmetic gives one path by two routes differ below it.
pub const TIE_TOLERANCE: f64 = 5e-7;

/// Another spoken form of `node` at the weight of its best ([`TIE_TOLERANCE`]), saying other
/// words, its spelled letters hyphenated: a tie the
/// verbalizer resolves arbitrarily, which is a grammar defect; `None` when
/// the best is alone at its weight, or the node is not spoken through the
/// verbalizer FST (a word, a plain sequence).
pub fn tied_spoken(
    verbalizer: &Verbalizer,
    node: &Node,
) -> Result<Option<String>, UnverbalizableReason> {
    match &node.core {
        Core::Unknown(_) => return Ok(None),
        Core::Sequence(_) if node.attachments.is_empty() => return Ok(None),
        Core::Text(text) if text.words.is_some() && node.attachments.is_empty() => {
            return Ok(None);
        }
        _ => {}
    }
    let linearization = Linearization::of(verbalizer.catalogues());
    let type_name = node.type_name().to_string();
    let labels = input_labels(verbalizer, linearization, node)?;
    let config = crate::backend::NBestConfig {
        n: 2,
        prune_band: None,
        ..crate::backend::NBestConfig::default()
    };
    let paths = verbalizer
        .transducer
        .n_best(&labels, &config)
        .map_err(|error| UnverbalizableReason::Marshal {
            message: error.to_string(),
        })?;
    let [best, second, ..] = paths.as_slice() else {
        return Ok(None);
    };
    if (f64::from(best.weight) - f64::from(second.weight)).abs() >= TIE_TOLERANCE {
        return Ok(None);
    }
    let (best, second) = (
        path_words(verbalizer, best, &type_name)?,
        path_words(verbalizer, second, &type_name)?,
    );
    if best == second {
        return Ok(None);
    }
    // The form the verbalizer does not say, whichever of the two it says.
    let spoken = verbalize_through_fst(verbalizer, linearization, node)?;
    let tied = if spoken == best { second } else { best };
    Ok(Some(render(&tied, verbalizer.catalogues())))
}

/// The byte that opens a reference to held words in the verbalizer's output.
const HELD_WORDS_REFERENCE: u8 = 0x1C;

/// `bytes` with each reference replaced by the words it refers to, through
/// the verbalizer's `NUMBER_WORDS` entry; `bytes` itself when it holds no
/// reference; a `Marshal` reason when it holds some and the verbalizer has
/// no such entry.
pub(crate) fn expand_held_words(
    held_words: Option<&dyn crate::backend::Transducer>,
    bytes: &[u8],
    type_name: &str,
) -> Result<Vec<u8>, UnverbalizableReason> {
    if !bytes.contains(&HELD_WORDS_REFERENCE) {
        return Ok(bytes.to_vec());
    }
    let Some(held_words) = held_words else {
        return Err(UnverbalizableReason::Marshal {
            message: "the verbalizer refers to held words and has no NUMBER_WORDS entry".into(),
        });
    };
    let labels: Vec<_> = bytes.iter().map(|byte| i32::from(*byte)).collect();
    held_words
        .best_path(&labels)
        .map_err(|error| UnverbalizableReason::Marshal {
            message: error.to_string(),
        })?
        .ok_or_else(|| UnverbalizableReason::NoPath {
            type_name: type_name.to_string(),
        })?
        .output_bytes()
        .map_err(|label| UnverbalizableReason::Marshal {
            message: format!("NUMBER_WORDS emitted the non-byte label {label}"),
        })
}

/// What `item` writes where a mark beside it may join it
/// ([`Linearization::joins`]): a text item its words as written, none for
/// one with no words (a spelled run, an expansion, a mark), which no
/// letter ends; any other item is read ([`Joined::Read`]).
fn writes(item: Option<&Node>) -> Joined<'_> {
    match item.map(|item| &item.core) {
        Some(Core::Text(text)) => Joined::Written(text.words.as_deref().unwrap_or_default()),
        _ => Joined::Read,
    }
}

#[cfg(test)]
mod tests;
