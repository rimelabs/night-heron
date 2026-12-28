//! Sentences and their scorable spans padded into one batch of the graph's
//! inputs ([`Collated`]), and the graph run over it (`run_collated`).

use super::SpanScorerError;
use super::features::{SentenceEncoding, SpanFeatures};

/// A batch of sentences and their scorable spans, padded into the graph's
/// input tensors (shapes in the field documentation).
pub struct Collated {
    pub(super) batch: usize,
    pub(super) sequence: usize,
    pub(super) spans: usize,
    pub(super) labels: usize,
    pub(super) components: usize,
    /// int64 [batch, sequence].
    pub(super) input_ids: Vec<i64>,
    /// int64 [batch, sequence].
    pub(super) attention_mask: Vec<i64>,
    /// int64 [spans]: each span's sentence row.
    span_sentence_index: Vec<i64>,
    /// float32 [spans, sequence].
    span_token_mask: Vec<f32>,
    /// int64 [spans, labels, components]; 0 is padding.
    pub(super) component_ids: Vec<i64>,
    /// int64 [spans, labels, components].
    segment_ids: Vec<i64>,
    /// float32 [spans, labels]: 1.0 on real labels.
    pub(super) label_mask: Vec<f32>,
    /// float32 [spans, labels].
    weight_delta: Vec<f32>,
    /// float32 [spans, labels].
    is_grammar_choice: Vec<f32>,
    /// float32 [spans, labels].
    rank_norm: Vec<f32>,
    /// Per span: its number of labels.
    span_slot_counts: Vec<usize>,
}

/// The least shape a collated batch is padded to, so that batches of
/// different sizes run in one shape: an engine whose input shapes change
/// between runs works its shapes out again on every run. Padded
/// sentences attend to no subword, padded spans cover no subword and
/// carry no label, and padded labels carry no component; no logit of a
/// padded span or label is read. The default pads nothing. Example:
/// `{sentences: 4, subword_multiple: 32, spans: 32, labels: 9,
/// components: 48}` runs two sentences of 20 and 27 subwords as four of
/// 32.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PaddedShape {
    /// Sentences in the batch at least.
    pub sentences: usize,
    /// The sequence is padded up to a multiple of this; 0 pads nothing.
    pub subword_multiple: usize,
    /// Spans in the batch at least.
    pub spans: usize,
    /// Labels per span at least.
    pub labels: usize,
    /// Components per label at least.
    pub components: usize,
}

/// Collate sentences with their scorable spans into one batch.
pub fn collate(sentences: &[(&SentenceEncoding, Vec<&SpanFeatures>)], pad_id: i64) -> Collated {
    collate_padded(sentences, pad_id, PaddedShape::default())
}

/// Collate sentences with their scorable spans into one batch of at
/// least `shape`.
pub fn collate_padded(
    sentences: &[(&SentenceEncoding, Vec<&SpanFeatures>)],
    pad_id: i64,
    shape: PaddedShape,
) -> Collated {
    let batch = sentences.len().max(shape.sentences);
    let sequence = sentences
        .iter()
        .map(|(sentence, _)| sentence.input_ids.len())
        .max()
        .unwrap_or(0);
    let sequence = match shape.subword_multiple {
        0 => sequence,
        multiple => sequence.max(1).div_ceil(multiple) * multiple,
    };
    let spans: Vec<(usize, &SpanFeatures)> = sentences
        .iter()
        .enumerate()
        .flat_map(|(row, (_, spans))| spans.iter().map(move |span| (row, *span)))
        .collect();
    let labels = spans
        .iter()
        .map(|(_, span)| span.slots.len())
        .max()
        .unwrap_or(0)
        .max(shape.labels);
    let components = spans
        .iter()
        .flat_map(|(_, span)| span.slots.iter())
        .map(|slot| slot.component_ids.len())
        .max()
        .unwrap_or(0)
        .max(shape.components);
    let span_rows = spans.len().max(shape.spans);

    let mut collated = Collated {
        batch,
        sequence,
        spans: span_rows,
        labels,
        components,
        input_ids: vec![pad_id; batch * sequence],
        attention_mask: vec![0; batch * sequence],
        span_sentence_index: vec![0; span_rows],
        span_token_mask: vec![0.0; span_rows * sequence],
        component_ids: vec![0; span_rows * labels * components],
        segment_ids: vec![0; span_rows * labels * components],
        label_mask: vec![0.0; span_rows * labels],
        weight_delta: vec![0.0; span_rows * labels],
        is_grammar_choice: vec![0.0; span_rows * labels],
        rank_norm: vec![0.0; span_rows * labels],
        span_slot_counts: spans.iter().map(|(_, span)| span.slots.len()).collect(),
    };
    for (row, (sentence, _)) in sentences.iter().enumerate() {
        for (column, id) in sentence.input_ids.iter().enumerate() {
            collated.input_ids[row * sequence + column] = *id;
            collated.attention_mask[row * sequence + column] = 1;
        }
    }
    for (span_index, (row, span)) in spans.iter().enumerate() {
        collated.span_sentence_index[span_index] = *row as i64;
        for token in &span.token_indices {
            collated.span_token_mask[span_index * sequence + token] = 1.0;
        }
        for (label_index, slot) in span.slots.iter().enumerate() {
            let base = (span_index * labels + label_index) * components;
            for (offset, id) in slot.component_ids.iter().enumerate() {
                collated.component_ids[base + offset] = *id;
                collated.segment_ids[base + offset] = slot.segment_ids[offset];
            }
            let flat = span_index * labels + label_index;
            collated.label_mask[flat] = 1.0;
            collated.weight_delta[flat] = slot.weight_delta as f32;
            collated.is_grammar_choice[flat] = slot.is_grammar_choice;
            collated.rank_norm[flat] = slot.rank_norm as f32;
        }
    }
    collated
}

/// Run the graph over a collated batch on `session`: per span, in order,
/// its logits over the span's own labels. A graph without a `logits`
/// output, or one of another shape, is [`SpanScorerError::Inference`].
pub(crate) fn run_collated(
    session: &mut ort::session::Session,
    collated: &Collated,
) -> Result<Vec<Vec<f32>>, SpanScorerError> {
    use ort::value::Tensor;
    let batch = [collated.batch, collated.sequence];
    let span_sequence = [collated.spans, collated.sequence];
    let cube = [collated.spans, collated.labels, collated.components];
    let grid = [collated.spans, collated.labels];
    let ort_err = SpanScorerError::onnx_runtime;
    let inputs = ort::inputs! {
      "input_ids" =>
        Tensor::from_array((batch, collated.input_ids.clone())).map_err(ort_err)?,
      "attention_mask" =>
        Tensor::from_array((batch, collated.attention_mask.clone()))
          .map_err(ort_err)?,
      "span_sentence_index" => Tensor::from_array((
        [collated.spans],
        collated.span_sentence_index.clone(),
      ))
      .map_err(ort_err)?,
      "span_token_mask" =>
        Tensor::from_array((span_sequence, collated.span_token_mask.clone()))
          .map_err(ort_err)?,
      "component_ids" =>
        Tensor::from_array((cube, collated.component_ids.clone()))
          .map_err(ort_err)?,
      "segment_ids" =>
        Tensor::from_array((cube, collated.segment_ids.clone()))
          .map_err(ort_err)?,
      "label_mask" =>
        Tensor::from_array((grid, collated.label_mask.clone()))
          .map_err(ort_err)?,
      "weight_delta" =>
        Tensor::from_array((grid, collated.weight_delta.clone()))
          .map_err(ort_err)?,
      "is_grammar_choice" =>
        Tensor::from_array((grid, collated.is_grammar_choice.clone()))
          .map_err(ort_err)?,
      "rank_norm" =>
        Tensor::from_array((grid, collated.rank_norm.clone())).map_err(ort_err)?,
    };
    let outputs = session.run(inputs).map_err(ort_err)?;
    let logits = outputs
        .get("logits")
        .ok_or_else(|| SpanScorerError::Inference("the graph has no logits output".to_string()))?;
    let (shape, flat) = logits.try_extract_tensor::<f32>().map_err(ort_err)?;
    collated.checked_span_logits(shape, flat)
}

/// A graph input's elements, by element type.
#[derive(Debug, Clone, Copy)]
pub enum InputData<'a> {
    /// An int64 input.
    Int64(&'a [i64]),
    /// A float32 input.
    Float32(&'a [f32]),
}

impl Collated {
    /// Every graph input in the order the export declares them: its name,
    /// shape and elements.
    pub fn inputs(&self) -> [(&'static str, Vec<usize>, InputData<'_>); 10] {
        let batch = vec![self.batch, self.sequence];
        let cube = vec![self.spans, self.labels, self.components];
        let grid = vec![self.spans, self.labels];
        [
            (
                "input_ids",
                batch.clone(),
                InputData::Int64(&self.input_ids),
            ),
            (
                "attention_mask",
                batch,
                InputData::Int64(&self.attention_mask),
            ),
            (
                "span_sentence_index",
                vec![self.spans],
                InputData::Int64(&self.span_sentence_index),
            ),
            (
                "span_token_mask",
                vec![self.spans, self.sequence],
                InputData::Float32(&self.span_token_mask),
            ),
            (
                "component_ids",
                cube.clone(),
                InputData::Int64(&self.component_ids),
            ),
            ("segment_ids", cube, InputData::Int64(&self.segment_ids)),
            (
                "label_mask",
                grid.clone(),
                InputData::Float32(&self.label_mask),
            ),
            (
                "weight_delta",
                grid.clone(),
                InputData::Float32(&self.weight_delta),
            ),
            (
                "is_grammar_choice",
                grid.clone(),
                InputData::Float32(&self.is_grammar_choice),
            ),
            ("rank_norm", grid, InputData::Float32(&self.rank_norm)),
        ]
    }

    /// The shape of the graph's `logits` output: `[spans, labels]`.
    pub fn logits_shape(&self) -> [usize; 2] {
        [self.spans, self.labels]
    }

    /// Per collated span that is not padding, in order, its logits over its
    /// own labels, from the graph's flat `[spans, labels]` output.
    pub fn span_logits(&self, flat: &[f32]) -> Vec<Vec<f32>> {
        self.span_slot_counts
            .iter()
            .enumerate()
            .map(|(span_index, count)| {
                flat[span_index * self.labels..span_index * self.labels + count].to_vec()
            })
            .collect()
    }

    /// [`Collated::span_logits`] of a graph output of `shape`; an output not
    /// of [`Collated::logits_shape`] is [`SpanScorerError::Inference`].
    pub fn checked_span_logits(
        &self,
        shape: &[i64],
        flat: &[f32],
    ) -> Result<Vec<Vec<f32>>, SpanScorerError> {
        let [spans, labels] = self.logits_shape();
        if shape != [spans as i64, labels as i64] || flat.len() != spans * labels {
            return Err(SpanScorerError::Inference(format!(
                "logits of shape {shape:?} with {} values for {spans} spans of \
         {labels} labels",
                flat.len()
            )));
        }
        Ok(self.span_logits(flat))
    }
}
