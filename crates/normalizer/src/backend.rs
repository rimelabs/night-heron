//! The FST operations the pipeline needs, as traits, so that the OpenFST
//! bindings and an in-memory fake are interchangeable.

use std::path::Path as FilePath;

use crate::classify::refusal::Cut;

/// An arc label as OpenFST carries it (`i32`; bytes `1..=255`, structural
/// symbols above, `0` epsilon).
pub type Label = i32;

/// One arc of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arc {
    /// Input label (`0` consumes nothing).
    pub ilabel: Label,
    /// Output label.
    pub olabel: Label,
    /// Tropical weight.
    pub weight: f32,
}

/// One successful path with its total weight.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// Arcs in order.
    pub arcs: Vec<Arc>,
    /// Total tropical weight (arc weights plus the final weight).
    pub weight: f32,
}

impl Path {
    /// Whether it outputs `label` where the input read so far is one of
    /// `positions` long ([`Lattice::without_output_at`]'s arcs).
    pub fn outputs_at(&self, label: Label, positions: &[usize]) -> bool {
        let mut at = 0;
        self.arcs.iter().any(|arc| {
            let found = arc.olabel == label && positions.contains(&at);
            at += usize::from(arc.ilabel != 0);
            found
        })
    }

    /// Output labels without epsilons.
    pub fn output_labels(&self) -> Vec<Label> {
        self.arcs
            .iter()
            .map(|arc| arc.olabel)
            .filter(|label| *label != 0)
            .collect()
    }

    /// Output labels without epsilons as bytes; the first label outside
    /// `1..=255` is the error.
    pub fn output_bytes(&self) -> Result<Vec<u8>, Label> {
        self.output_labels()
            .into_iter()
            .map(|label| u8::try_from(label).map_err(|_| label))
            .collect()
    }
}

/// Parameters of the n-best search.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NBestConfig {
    /// How many distinct label sequences at most.
    pub n: usize,
    /// Prune band over the best path's weight; `None` keeps everything.
    pub prune_band: Option<f32>,
    /// Refuse when lazy determinization exceeds this many states.
    pub state_cap: usize,
}

impl Default for NBestConfig {
    fn default() -> Self {
        NBestConfig {
            n: 8,
            prune_band: Some(210.0),
            state_cap: 250_000,
        }
    }
}

/// Backend failures.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum BackendError {
    /// The n-best determinization exceeded the state cap.
    #[error("determinization exceeded the state cap of {cap} states")]
    StateCapExceeded {
        /// The cap.
        cap: usize,
    },
    /// Anything else, with the operation named.
    #[error("{operation}: {message}")]
    Failed {
        /// The operation.
        operation: &'static str,
        /// The message.
        message: String,
    },
}

/// One input composed with a transducer, searched as often as needed
/// without composing again.
pub trait Lattice {
    /// The best path, or `None` when nothing is accepted
    /// ([`Transducer::best_path`]).
    fn best_path(&self) -> Result<Option<Path>, BackendError>;
    /// The n best distinct paths, best first ([`Transducer::n_best`]).
    fn n_best(&self, config: &NBestConfig) -> Result<Vec<Path>, BackendError>;
    /// This lattice without the arcs that output a label of `cuts` from a state
    /// where its positions hold the count of input labels read before it; `None`
    /// where the lattice has no start state, accepting nothing to cut. Only
    /// the runtime's one place of removal ([`crate::classify::refusal`])
    /// holds the [`Cut`] it takes.
    fn without_output_at(
        &self,
        cuts: &[(Label, &[usize])],
        cut: Cut,
    ) -> Result<Option<Box<dyn Lattice + '_>>, BackendError>;
    /// Each of `paths`, a path of the same input through a transducer that
    /// writes what this lattice's writes but for its `markers` (output labels
    /// that weigh nothing and say nothing), with the markers of its cheapest
    /// derivation here spliced in among its output labels where they stand,
    /// as arcs that read nothing and weigh nothing. A derivation reads the
    /// path's input labels and writes its output labels however its arcs pair
    /// them; `None` for a path this lattice does not derive.
    fn with_markers(
        &self,
        paths: &[Path],
        markers: &[Label],
    ) -> Result<Vec<Option<Path>>, BackendError>;
}

/// A loaded, immutable transducer (one FAR entry).
pub trait Transducer: Send + Sync {
    /// The input-side symbol table, if any.
    fn input_symbols(&self) -> Option<Vec<(Label, String)>>;
    /// The output-side symbol table, if any.
    fn output_symbols(&self) -> Option<Vec<(Label, String)>>;
    /// Compose a linear input with this transducer, remove epsilons, and
    /// return the best path, or `None` when nothing is accepted.
    fn best_path(&self, input: &[Label]) -> Result<Option<Path>, BackendError> {
        self.lattice(input)?.best_path()
    }
    /// The n best distinct `(input, output)` label sequences with their
    /// alignment, best first; empty when nothing is accepted.
    fn n_best(&self, input: &[Label], config: &NBestConfig) -> Result<Vec<Path>, BackendError> {
        self.lattice(input)?.n_best(config)
    }
    /// Up to `limit` paths of the transducer itself (for a data entry such
    /// as `ORDER`, which is a linear acceptor).
    fn paths(&self, limit: usize) -> Result<Vec<Path>, BackendError>;
    /// Compose a linear input with this transducer once, for every search.
    /// The searches return what [`Transducer::best_path`] and
    /// [`Transducer::n_best`] return for the same input.
    fn lattice<'a>(&'a self, input: &[Label]) -> Result<Box<dyn Lattice + 'a>, BackendError>;
}

/// An open FST archive.
pub trait Archive: Send + Sync {
    /// Every entry name.
    fn entry_names(&self) -> Result<Vec<String>, BackendError>;
    /// Load one entry.
    fn get(&self, key: &str) -> Result<Box<dyn Transducer>, BackendError>;
}

/// Opens archives.
pub trait Backend: Send + Sync {
    /// Open a FAR.
    fn open(&self, path: &FilePath) -> Result<Box<dyn Archive>, BackendError>;

    /// Open a FAR held in memory without touching the file system. Backends
    /// that cannot return `Failed`.
    fn open_bytes(&self, bytes: &[u8]) -> Result<Box<dyn Archive>, BackendError> {
        let _ = bytes;
        Err(BackendError::Failed {
            operation: "FAR open",
            message: "this backend cannot open an archive from memory".into(),
        })
    }
}

#[cfg(test)]
mod tests;
