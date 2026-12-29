//! An export's runtime contract: the versions and limits it must declare,
//! its sidecars as read from its directory ([`ExportContract`],
//! [`Vocabulary`]), and its pairing with a grammar ([`check_pairing`]).

use super::super::components::{EncodedLabel, MAXIMUM_NODE_INDEX};
use super::SpanScorerError;
use crate::fingerprint::GrammarFingerprint;
use md5::{Digest, Md5};
use std::collections::HashMap;
use std::path::Path;

/// Sentences are tokenized with truncation at this many subwords,
/// specials included; an export that declares another length in `io.json`
/// (`maximum_sequence_length`) is refused.
pub const MAXIMUM_SEQUENCE_LENGTH: usize = 128;
/// A label's components are truncated at this many.
pub const MAXIMUM_COMPONENTS_PER_LABEL: usize = 48;
/// Components outside the vocabulary hash into this many buckets.
pub const HASH_BUCKET_COUNT: u32 = 512;
/// The label encoding the vocabulary must declare.
pub const ENCODING_RULES: &str = "hss_components v1";
/// The component policy version `io.json` must declare.
pub const COMPONENT_POLICY_VERSION: u32 = 2;
/// The fallback-tier masking version the masking sidecar must declare.
pub const MASKING_VERSION: u32 = 2;

#[derive(Debug, serde::Deserialize)]
pub(super) struct VocabularyFile {
    component_to_id: HashMap<String, i64>,
    hash_bucket_count: u32,
    maximum_components_per_label: usize,
    maximum_node_index: u32,
    encoding_rules: String,
}

/// The label component vocabulary, with a deterministic hash bucket for a
/// component unseen at training time.
#[derive(Debug)]
pub struct Vocabulary {
    pub(super) component_to_id: HashMap<String, i64>,
    pub(super) hash_base: i64,
}

impl Vocabulary {
    /// The vocabulary of `file`, read from `path`; one whose limits or
    /// encoding are not the span scorer's, or whose ids are not `1..=N` each once,
    /// is [`SpanScorerError::Contract`].
    pub(super) fn from_file(file: VocabularyFile, path: &Path) -> Result<Self, SpanScorerError> {
        let contract = |ok: bool, message: &str| {
            if ok {
                Ok(())
            } else {
                Err(SpanScorerError::Contract {
                    path: path.to_path_buf(),
                    message: message.to_string(),
                })
            }
        };
        contract(
            file.hash_bucket_count == HASH_BUCKET_COUNT,
            "hash_bucket_count is not 512",
        )?;
        contract(
            file.maximum_components_per_label == MAXIMUM_COMPONENTS_PER_LABEL,
            "maximum_components_per_label is not 48",
        )?;
        contract(
            file.maximum_node_index == MAXIMUM_NODE_INDEX,
            "maximum_node_index is not 24",
        )?;
        contract(
            file.encoding_rules == ENCODING_RULES,
            "unknown encoding_rules",
        )?;
        // Ids are 1 to N, each once: 0 is padding and the hash buckets begin
        // at N + 1.
        let mut ids: Vec<i64> = file.component_to_id.values().copied().collect();
        ids.sort_unstable();
        contract(
            ids.iter().zip(1..).all(|(id, expected)| *id == expected),
            "component_to_id ids are not 1 to N, each once",
        )?;
        Ok(Vocabulary {
            hash_base: 1 + file.component_to_id.len() as i64,
            component_to_id: file.component_to_id,
        })
    }

    /// The id of one component: the vocabulary's, or for a component
    /// outside it a hash bucket after the vocabulary's ids (the first four
    /// bytes of the component's md5, little-endian, modulo 512).
    pub fn component_id(&self, component: &str) -> i64 {
        if let Some(id) = self.component_to_id.get(component) {
            return *id;
        }
        let digest = Md5::digest(component.as_bytes());
        let low = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]);
        self.hash_base + i64::from(low % HASH_BUCKET_COUNT)
    }

    /// (component ids, node indices), truncated at
    /// [`MAXIMUM_COMPONENTS_PER_LABEL`] components.
    pub fn encode(&self, encoded: &EncodedLabel) -> (Vec<i64>, Vec<i64>) {
        let pairs =
            &encoded.components[..encoded.components.len().min(MAXIMUM_COMPONENTS_PER_LABEL)];
        (
            pairs
                .iter()
                .map(|(_, component)| self.component_id(component))
                .collect(),
            pairs.iter().map(|(index, _)| i64::from(*index)).collect(),
        )
    }
}

#[derive(Debug, serde::Deserialize)]
pub(super) struct MaskingMarker {
    pub(super) version: u32,
    /// A masking rule keyed on one reading's rendering, which the span scorer does
    /// not apply: an export that sets it is refused.
    #[serde(default)]
    pub(super) unknown_scheme_delta: Option<f64>,
}

#[derive(Debug, serde::Deserialize)]
struct IoThreshold {
    tau: Option<f64>,
}

#[derive(Debug, serde::Deserialize)]
struct IoCountsFar {
    far_fingerprint: String,
}

#[derive(Debug, serde::Deserialize)]
struct IoComponentPolicy {
    version: u32,
}

#[derive(Debug, serde::Deserialize)]
struct IoDeference {
    recommended_threshold: IoThreshold,
    component_training_counts_far: IoCountsFar,
    component_policy: IoComponentPolicy,
}

#[derive(Debug, serde::Deserialize)]
struct IoContract {
    deference: IoDeference,
    #[serde(default)]
    label_capacity: Option<usize>,
    #[serde(default)]
    maximum_sequence_length: Option<usize>,
}

pub(super) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, SpanScorerError> {
    let bytes = std::fs::read(path).map_err(|source| SpanScorerError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_slice(&bytes).map_err(|error| SpanScorerError::Contract {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

/// The pairing and threshold an export declares, read from its `io.json`
/// without loading the model.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportContract {
    /// The fingerprint of the grammar the model was trained against
    /// ([`GrammarFingerprint`]), as `io.json` names it.
    pub far_fingerprint: String,
    /// The export's deference threshold, when it ships one.
    pub tau: Option<f64>,
    /// The most labels a span carries, as the model was trained, when the
    /// export declares it; else [`label_capacity`] of the span scorer's search.
    pub label_capacity: Option<usize>,
}

/// The most labels an export may declare a span carries.
pub const MAXIMUM_LABEL_CAPACITY: usize = 64;

/// The labels a span carries under a search of `n_best` paths: the
/// one-best and the n best, each of which may read the span its own way.
pub fn label_capacity(n_best: usize) -> usize {
    n_best + 1
}

impl ExportContract {
    /// Read `io.json` from an export directory, refused when it declares a
    /// component policy, a label capacity or a sequence length the span scorer
    /// does not support.
    pub fn read(export: &Path) -> Result<Self, SpanScorerError> {
        let path = export.join("io.json");
        let contract: IoContract = read_json(&path)?;
        if contract.deference.component_policy.version != COMPONENT_POLICY_VERSION {
            return Err(SpanScorerError::Contract {
                path,
                message: format!(
                    "component policy version {} is not {COMPONENT_POLICY_VERSION}",
                    contract.deference.component_policy.version
                ),
            });
        }
        if let Some(capacity) = contract
            .label_capacity
            .filter(|capacity| !(2..=MAXIMUM_LABEL_CAPACITY).contains(capacity))
        {
            return Err(SpanScorerError::Contract {
                path,
                message: format!(
                    "label capacity {capacity} is not from 2 to {MAXIMUM_LABEL_CAPACITY}"
                ),
            });
        }
        if let Some(length) = contract
            .maximum_sequence_length
            .filter(|length| *length != MAXIMUM_SEQUENCE_LENGTH)
        {
            return Err(SpanScorerError::Contract {
                path,
                message: format!(
                    "maximum sequence length {length} is not the \
           {MAXIMUM_SEQUENCE_LENGTH} subwords the span scorer feeds"
                ),
            });
        }
        Ok(ExportContract {
            far_fingerprint: contract
                .deference
                .component_training_counts_far
                .far_fingerprint,
            tau: contract.deference.recommended_threshold.tau,
            label_capacity: contract.label_capacity,
        })
    }
}

/// Check that an export is paired with the grammar whose fingerprint is
/// `grammar`, reading only its `io.json`. [`super::OnnxScorer::load`] applies the
/// same check; a caller can apply it first to refuse a mismatched pair
/// before opening anything else.
pub fn check_pairing(
    export: &Path,
    grammar: &GrammarFingerprint,
) -> Result<ExportContract, SpanScorerError> {
    let contract = ExportContract::read(export)?;
    if contract.far_fingerprint != grammar.to_string() {
        return Err(SpanScorerError::Unpaired {
            export: export.to_path_buf(),
            model: contract.far_fingerprint,
            grammar: *grammar,
        });
    }
    Ok(contract)
}
