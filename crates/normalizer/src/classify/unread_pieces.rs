//! A sentence with no path read around what no path reads: the pieces no
//! path reads, found by halving its words, kept as written words; and a
//! sentence every path of which reads across a bypassed directive, read
//! run by run between its directives.

use super::paths::ClassifiedPath;
use super::search::{Alone, Part, Run, Unreadable};
use super::sentence_layer::set_space_after;
use super::spans::directive_span;
use super::{classify_keeping, empty_analysis};
use crate::error::Error;
use night_heron_structure::envelope::*;

/// The sentence read run by run, where every path of it reads a structure
/// across a directive that bypassed the classifier
/// ([`Unreadable::CrossesDirectives`]: `May[5]` with its brackets taken as
/// written, `May 5` to the classifier): each run of its words between those
/// directives ([`spans_between`]) read on its own text as a sentence is
/// ([`Part::Run`]), the scorer reading it in the sentence, and each
/// directive read as itself. The runs together compose about one search of
/// the sentence. A run no path reads is read around what no path reads in
/// it ([`read_around`]), those pieces kept as written. Each run's
/// paths are pushed to `kept` after the runs before it, their ranks and its
/// candidates' grammar ranks after theirs. A run that reads nothing is
/// kept as written, its diagnostic saying why; the sentence is not
/// searched again whole. `None` where the sentence has no words.
pub(super) fn read_between_directives(
    run: &mut Run<'_>,
    sentence: &str,
    n_best: &crate::backend::NBestConfig,
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Option<SentenceAnalysis>, Error> {
    let directives = run.reading.directives.clone();
    let words = run.reading.words.clone();
    if words.is_empty() {
        return Ok(None);
    }
    let bypassed: Vec<CodepointRange> =
        directives.iter().map(|directive| directive.range).collect();
    let mut analysis = empty_analysis(run.grammar, sentence);
    analysis
        .diagnostics
        .push("every path read across a directive; its runs were read apart".into());
    let mut parts = Vec::new();
    let mut unread = Vec::new();
    let mut next_rank = 0;
    for piece in spans_between(&words, &bypassed) {
        let run_words: Vec<CodepointRange> = words
            .iter()
            .filter(|word| piece.start <= word.start && word.end <= piece.end)
            .copied()
            .collect();
        let (mut part, part_kept) =
            match read_run(run, sentence, piece, &run_words, &bypassed, n_best)? {
                Ok(read) => read,
                Err(why) => {
                    unread.push(piece);
                    analysis
                        .diagnostics
                        .push(format!("the run at {piece:?} {why}; kept as written"));
                    continue;
                }
            };
        let ranks = part_kept
            .iter()
            .map(|path| path.rank)
            .chain(part.spans.iter().flat_map(|span| {
                span.candidates
                    .iter()
                    .map(|candidate| candidate.source.grammar_rank)
            }))
            .max()
            .map_or(0, |rank| rank + 1);
        for span in &mut part.spans {
            for candidate in &mut span.candidates {
                candidate.source.grammar_rank += next_rank;
            }
        }
        kept.extend(part_kept.into_iter().map(|path| ClassifiedPath {
            rank: path.rank + next_rank,
            spans: shifted(&path.spans, piece.start),
            nodes: shifted(&path.nodes, piece.start),
            ..path
        }));
        next_rank += ranks;
        parts.push((piece.start, part));
    }
    let mut spans = Vec::new();
    let mut tokens = Vec::new();
    for (offset, part) in parts {
        if part.status != AnalysisStatus::Ok {
            analysis.status = part.status;
        }
        if part.provenance.model_version.is_some() {
            analysis.provenance.model_version = part.provenance.model_version;
        }
        analysis.diagnostics.extend(part.diagnostics);
        let first = spans.len();
        spans.extend(part.spans.into_iter().map(|span| {
            AnalyzedSpan {
                range: shifted(&[span.range], offset)[0],
                links: span
                    .links
                    .iter()
                    .map(|link| SpanLink {
                        target: link.target + first,
                        ..*link
                    })
                    .collect(),
                ..span
            }
        }));
        tokens.extend(
            part.tokens
                .into_iter()
                .map(|token| shifted_token(token, offset, first)),
        );
    }
    for range in unread {
        tokens.push(SentenceToken::Word {
            range,
            text: range.slice(sentence).to_string(),
            space_after: false,
        });
    }
    for found in &directives {
        tokens.push(SentenceToken::Span {
            range: found.range,
            span_index: spans.len(),
            space_after: false,
        });
        spans.push(directive_span(found));
    }
    analysis.spans = in_sentence_order(spans, &mut tokens);
    tokens.sort_by_key(|token| token.range().start);
    set_space_after(&mut tokens);
    analysis.tokens = tokens;
    Ok(Some(analysis))
}

/// `spans` in sentence order, by range, each span's links and each of
/// `tokens`' `span_index` following its span.
pub(super) fn in_sentence_order(
    spans: Vec<AnalyzedSpan>,
    tokens: &mut [SentenceToken],
) -> Vec<AnalyzedSpan> {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|&index| (spans[index].range.start, spans[index].range.end));
    let mut index_of = vec![0; spans.len()];
    for (at, &index) in order.iter().enumerate() {
        index_of[index] = at;
    }
    for token in tokens.iter_mut() {
        if let SentenceToken::Span { span_index, .. } = token {
            *span_index = index_of[*span_index];
        }
    }
    let mut spans: Vec<Option<AnalyzedSpan>> = spans.into_iter().map(Some).collect();
    order
        .iter()
        .map(|&index| {
            let mut span = spans[index].take().expect("each span once");
            for link in &mut span.links {
                link.target = index_of[link.target];
            }
            span
        })
        .collect()
}

/// The run `piece` of `sentence`, its words `run_words`, read on its own
/// ([`Part::Run`]), with the paths it kept; where no path reads it, read
/// around what no path reads in it ([`read_around`]). `Err` says why it
/// reads nothing.
fn read_run(
    run: &mut Run<'_>,
    sentence: &str,
    piece: CodepointRange,
    run_words: &[CodepointRange],
    bypassed: &[CodepointRange],
    n_best: &crate::backend::NBestConfig,
) -> Result<Result<(SentenceAnalysis, Vec<ClassifiedPath>), &'static str>, Error> {
    let alone = Alone {
        sentence,
        offset: piece.start,
        part: Part::Run,
    };
    let mut part_kept = Vec::new();
    let text = piece.slice(sentence);
    match classify_keeping(run, text, n_best, Some(alone), &[], &mut part_kept)? {
        Ok(part) if part.status != AnalysisStatus::NoPath => Ok(Ok((part, part_kept))),
        Ok(_) | Err(Unreadable::NoPath(_) | Unreadable::CrossesDirectives(_)) => {
            part_kept.clear();
            let around = Around {
                sentence,
                piece,
                words: run_words,
                bypassed,
                alone: Some(alone),
            };
            Ok(read_around(run, around, n_best, &mut part_kept)?
                .map(|part| (part, part_kept))
                .ok_or("has no path"))
        }
        Err(Unreadable::Unsupported(_)) => Ok(Err("is no text the runtime reads")),
        Err(Unreadable::Pathological(_)) => Ok(Err("reads pathologically")),
    }
}

/// `ranges` moved `by` code points.
fn shifted(ranges: &[CodepointRange], by: usize) -> Vec<CodepointRange> {
    ranges
        .iter()
        .map(|range| CodepointRange::new(range.start + by, range.end + by))
        .collect()
}

/// `token` of a part of a sentence that starts at code point `by`, as a
/// token of the sentence whose part's spans start at index `first`.
fn shifted_token(token: SentenceToken, by: usize, first: usize) -> SentenceToken {
    let moved = |range: CodepointRange| shifted(&[range], by)[0];
    match token {
        SentenceToken::Word {
            range,
            text,
            space_after,
        } => SentenceToken::Word {
            range: moved(range),
            text,
            space_after,
        },
        SentenceToken::Punctuation {
            range,
            mark,
            attached_to_previous,
            pause,
            role,
            space_after,
        } => SentenceToken::Punctuation {
            range: moved(range),
            mark,
            attached_to_previous,
            pause,
            role,
            space_after,
        },
        SentenceToken::Span {
            range,
            span_index,
            space_after,
        } => SentenceToken::Span {
            range: moved(range),
            span_index: span_index + first,
            space_after,
        },
        SentenceToken::Directive {
            range,
            kind,
            text,
            space_after,
        } => SentenceToken::Directive {
            range: moved(range),
            kind,
            text,
            space_after,
        },
    }
}

/// The sentence read with each piece of it that no path of the classifier
/// reads kept as a written word, where the sentence as a whole has no path
/// (`~20years`, `@$899,`, ja `₂20年`): the rest of it is read, never passed
/// through. The pieces are found among the sentence's words
/// ([`written_word_ranges`]) by [`unreadable_pieces`]. A directive is no part
/// of any word, so one whose text holds a space (`spell(New York)`) stays
/// whole. `None` where no piece is found, where nothing else is left to read
/// (every word unread and no directive), or where the rest still has no path.
pub(super) fn read_around_unreadable(
    run: &mut Run<'_>,
    sentence: &str,
    n_best: &crate::backend::NBestConfig,
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Option<SentenceAnalysis>, Error> {
    let reading = run.reading;
    let bypassed: Vec<CodepointRange> = reading
        .directives
        .iter()
        .map(|directive| directive.range)
        .collect();
    let around = Around {
        sentence,
        piece: CodepointRange::new(0, sentence.chars().count()),
        words: &reading.words,
        bypassed: &bypassed,
        alone: None,
    };
    read_around(run, around, n_best, kept)
}

/// A piece of a sentence to read around what no path reads in it
/// ([`read_around`]).
struct Around<'a> {
    /// The sentence.
    sentence: &'a str,
    /// The piece's code points in it: the whole sentence, or a run between
    /// directives ([`read_between_directives`]).
    piece: CodepointRange,
    /// The piece's words outside its directives ([`written_word_ranges`]).
    words: &'a [CodepointRange],
    /// The sentence's directives that bypassed the classifier.
    bypassed: &'a [CodepointRange],
    /// How the piece is read where it is no whole sentence.
    alone: Option<Alone<'a>>,
}

/// `around`'s piece read with each part of it no path reads kept as a
/// written word ([`unreadable_pieces`], parted at the directives between
/// its words), the rest read, never passed through; its ranges are the
/// piece's own code points. `None` where no part is found, where nothing
/// else is left to read (every word unread and no directive in the piece),
/// or where the rest still has no path.
fn read_around(
    run: &mut Run<'_>,
    around: Around<'_>,
    n_best: &crate::backend::NBestConfig,
    kept: &mut Vec<ClassifiedPath>,
) -> Result<Option<SentenceAnalysis>, Error> {
    let Around {
        sentence,
        piece,
        words,
        bypassed,
        alone,
    } = around;
    if words.is_empty() {
        return Ok(None);
    }
    let unread = unreadable_pieces(run, words, bypassed)?;
    let every_word = words.iter().all(|word| {
        unread
            .iter()
            .any(|part| part.start <= word.start && word.end <= part.end)
    });
    let holds_directive = bypassed
        .iter()
        .any(|directive| piece.start <= directive.start && directive.end <= piece.end);
    if unread.is_empty() || every_word && !holds_directive {
        return Ok(None);
    }
    let text = piece.slice(sentence);
    // The classifier reads the pieces as spaces (`blank`).
    let mut analysis = match classify_keeping(run, text, n_best, alone, &unread, kept)? {
        Ok(analysis) if analysis.status != AnalysisStatus::NoPath => analysis,
        Ok(_) | Err(Unreadable::NoPath(_) | Unreadable::CrossesDirectives(_)) => {
            return Ok(None);
        }
        Err(unreadable) => unreadable.into_analysis(run.grammar, text),
    };
    analysis.input = text.to_string();
    for part in unread {
        let range = CodepointRange::new(part.start - piece.start, part.end - piece.start);
        analysis.tokens.push(SentenceToken::Word {
            range,
            text: part.slice(sentence).to_string(),
            space_after: false,
        });
    }
    analysis.tokens.sort_by_key(|token| token.range().start);
    set_space_after(&mut analysis.tokens);
    analysis
        .diagnostics
        .push("runs no path reads kept as written".into());
    Ok(Some(analysis))
}

/// The pieces of the text over `words` (consecutive words of `sentence`
/// that, together, no path reads) that no path reads, each as short as the
/// halving finds it: the words are halved, at the space nearest their middle
/// or else at the word boundary nearest it, and each half no path reads is
/// halved again, down to one word. Where both halves read but the whole does
/// not, the piece is the fewest words across the cut that no path reads,
/// grown one word at a time on alternate sides. Each step composes at most
/// the two halves of a piece, or one window per word of it, so a sentence
/// of `w` words composes at most `w` times per halving level; past the
/// sentence's compositions ([`Run::compose_sparing`]) a piece not yet
/// searched ([`ReadAlone::Unsearched`]) is one no path reads, kept whole.
/// A piece is parted at the `directives` between its words
/// ([`spans_between`]).
fn unreadable_pieces(
    run: &mut Run<'_>,
    words: &[CodepointRange],
    directives: &[CodepointRange],
) -> Result<Vec<CodepointRange>, Error> {
    let span =
        |words: &[CodepointRange]| CodepointRange::new(words[0].start, words[words.len() - 1].end);
    if words.len() == 1 {
        return Ok(vec![span(words)]);
    }
    let cut = halving_cut(words);
    let (left, right) = words.split_at(cut);
    let left_read = reads_alone(run, span(left))?;
    let right_read = reads_alone(run, span(right))?;
    if left_read == ReadAlone::Reads && right_read == ReadAlone::Reads {
        let (mut before, mut after) = (1, 1);
        loop {
            let window = &words[cut - before..cut + after];
            if window.len() == words.len() || reads_alone(run, span(window))? != ReadAlone::Reads {
                return Ok(spans_between(window, directives));
            }
            if before < cut && (before <= after || cut + after == words.len()) {
                before += 1;
            } else {
                after += 1;
            }
        }
    }
    let mut pieces = Vec::new();
    for (half, read) in [(left, left_read), (right, right_read)] {
        match read {
            ReadAlone::Reads => {}
            ReadAlone::Unread => pieces.extend(unreadable_pieces(run, half, directives)?),
            ReadAlone::Unsearched => pieces.extend(spans_between(half, directives)),
        }
    }
    Ok(pieces)
}

/// The text over `words`, parted at each of `directives` between two of
/// them (`~1spell(x)b`: `~1` and `b`): a piece kept as written holds no
/// directive, which the sentence reads apart.
fn spans_between(words: &[CodepointRange], directives: &[CodepointRange]) -> Vec<CodepointRange> {
    let parted = |at: usize| {
        directives.iter().any(|directive| {
            words[at - 1].end <= directive.start && directive.end <= words[at].start
        })
    };
    let mut spans = Vec::new();
    let mut start = 0;
    for at in (1..words.len()).filter(|&at| parted(at)) {
        spans.push(CodepointRange::new(words[start].start, words[at - 1].end));
        start = at;
    }
    spans.push(CodepointRange::new(
        words[start].start,
        words[words.len() - 1].end,
    ));
    spans
}

/// Where [`unreadable_pieces`] halves `words` (two or more): before the word
/// after the space nearest their middle, else before the word nearest it.
fn halving_cut(words: &[CodepointRange]) -> usize {
    let middle = words.len() / 2;
    let spaced = |at: &usize| words[at - 1].end < words[*at].start;
    let nearest =
        |cuts: &mut dyn Iterator<Item = usize>| cuts.min_by_key(|at| (at.abs_diff(middle), *at));
    nearest(&mut (1..words.len()).filter(spaced))
        .or_else(|| nearest(&mut (1..words.len())))
        .expect("two or more words have a cut")
}

/// What a search of a piece of a sentence on its own finds
/// ([`reads_alone`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadAlone {
    /// Some path of the classifier reads it, or it holds nothing to read.
    Reads,
    /// No path reads it.
    Unread,
    /// It was not searched: the sentence has no composition to spare
    /// ([`Run::compose_sparing`]).
    Unsearched,
}

/// Whether some path of the classifier reads `range` of the sentence on
/// its own.
fn reads_alone(run: &mut Run<'_>, range: CodepointRange) -> Result<ReadAlone, Error> {
    let (_, text, _) = run.reading.input(range, &[]);
    if text.trim().is_empty() {
        return Ok(ReadAlone::Reads);
    }
    Ok(match run.compose_sparing(text.as_bytes())? {
        Some(lattice) if lattice.best_path()?.is_some() => ReadAlone::Reads,
        Some(_) => ReadAlone::Unread,
        None => ReadAlone::Unsearched,
    })
}
