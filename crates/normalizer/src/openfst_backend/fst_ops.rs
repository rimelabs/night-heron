//! The FST operations the normalizer runs on its lattices, over the
//! `openfst` crate's FSTs: the lookahead composition of a linear input with
//! a classifier, the lattice cut and the marker search of the refusal and
//! listing steps, and the fast epsilon removal of a composed lattice. Each
//! runs in C++ (`bridge/fst_ops.cc`) on the OpenFST objects the `openfst`
//! crate owns, and builds its result as an FST that crate adopts.

use std::ffi::c_void;

use cxx::UniquePtr;
use openfst::{Fst, FstView};

use super::fst_ops_ffi as ffi;
use crate::backend::{Arc, Path};

/// Failures of the operations here.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FstOpsError {
    /// An OpenFST operation left its result in the error state, or the
    /// bridge refused its arguments.
    #[error("{operation} failed: {message}")]
    Operation {
        /// The operation that failed.
        operation: &'static str,
        /// What went wrong.
        message: String,
    },
    /// An input label that is not positive: `0` is epsilon and reads
    /// nothing, and a negative label is no label of a linear input.
    #[error("invalid input label {label}")]
    InvalidLabel {
        /// The offending label.
        label: i32,
    },
}

impl FstOpsError {
    fn exception(operation: &'static str, exception: cxx::Exception) -> Self {
        FstOpsError::Operation {
            operation,
            message: exception.what().to_owned(),
        }
    }

    fn openfst(operation: &'static str, error: openfst::Error) -> Self {
        FstOpsError::Operation {
            operation,
            message: error.to_string(),
        }
    }

    fn malformed(operation: &'static str, what: &str) -> Self {
        FstOpsError::Operation {
            operation,
            message: format!("malformed path set from the bridge: {what}"),
        }
    }
}

/// A grammar prepared for composition with a linear input by
/// [`compose_lookahead`]: the grammar, sorted on input labels, with what
/// each state can read next once it has followed any input epsilons.
/// Composition never enters a state that cannot read the input's next
/// label, so it does not explore the dead ends a plain composition builds
/// only to remove (a union of many token types, each opening with inserted
/// markup, has many).
///
/// `Send + Sync`: everything is immutable once built, OpenFST documents
/// `ConstFst` as thread-safe, and every composition keeps its state in
/// objects of its own inside the bridge call.
pub struct LookAheadFst {
    inner: UniquePtr<ffi::LookAheadFstHandle>,
}

// SAFETY: see the type's documentation; no bridge function takes a mutable
// reference to the handle.
unsafe impl Send for LookAheadFst {}
unsafe impl Sync for LookAheadFst {}

impl LookAheadFst {
    /// Prepares a copy of `fst`, sorted on input labels unless it is already;
    /// `fst` is left as it is. Composition also reads ahead over each run of
    /// `run_labels` in the input (a word's letters and digits) to the label
    /// after it, never entering a state that cannot read past the run; the
    /// result is the same for any `run_labels`, which only spare the dead
    /// ends. Refuses an FST in OpenFST's error state or with an arc to a
    /// state it does not have.
    pub fn try_new(fst: &(impl FstView + ?Sized), run_labels: &[i32]) -> Result<Self, FstOpsError> {
        openfst::initialize();
        // SAFETY: the pointer is to the FST `fst` owns, valid for the borrow,
        // and the bridge only reads through it during the call.
        let inner = unsafe { ffi::fst_to_lookahead(fst.as_raw_expanded_fst().cast(), run_labels) }
            .map_err(|exception| FstOpsError::exception("lookahead FST construction", exception))?;
        Ok(LookAheadFst { inner })
    }

    /// Number of states.
    #[must_use]
    pub fn num_states(&self) -> usize {
        usize::try_from(ffi::lookahead_fst_num_states(&self.inner)).unwrap_or(0)
    }
}

impl std::fmt::Debug for LookAheadFst {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LookAheadFst")
            .field("num_states", &self.num_states())
            .finish()
    }
}

/// The `openfst` crate's ownership of a `VectorFst` the bridge built.
fn adopt(raw: *mut ffi::StdVectorFst, operation: &'static str) -> Result<Fst, FstOpsError> {
    // SAFETY: the bridge returns a `new`-allocated VectorFst it keeps no
    // pointer to, so the crate becomes its only owner.
    unsafe { Fst::from_raw_vector_fst(raw.cast::<c_void>()) }
        .map_err(|error| FstOpsError::openfst(operation, error))
}

/// Composition of the linear input `labels` with a grammar prepared for
/// lookahead, expanded into an owned [`Fst`]: the FST `openfst::compose`
/// returns for the same input and the grammar `right` was built from, the
/// same states numbered in the same order with the same arcs in the same
/// order, and the grammar's output symbols. Every label must be positive
/// ([`FstOpsError::InvalidLabel`] otherwise).
pub fn compose_lookahead(labels: &[i32], right: &LookAheadFst) -> Result<Fst, FstOpsError> {
    if let Some(&label) = labels.iter().find(|&&label| label <= 0) {
        return Err(FstOpsError::InvalidLabel { label });
    }
    openfst::initialize();
    let raw = ffi::compose_lookahead(labels, &right.inner)
        .map_err(|exception| FstOpsError::exception("lookahead compose", exception))?;
    adopt(raw, "lookahead compose")
}

/// `lattice`, the composition of a linear input, without each arc that
/// writes one of `cuts`' labels from a state at its input position (each
/// `(label, position)`, the position counted in input labels from the
/// start), connected; its symbol tables are kept. Every path to a state of
/// such a lattice reads as many input labels, so each state has one
/// position; a lattice with a state two paths reach at different positions
/// is an error.
pub fn without_output_at(
    lattice: &(impl FstView + ?Sized),
    cuts: &[(i32, usize)],
) -> Result<Fst, FstOpsError> {
    let cuts = cuts
        .iter()
        .map(|&(label, position)| {
            let position = i64::try_from(position).map_err(|_| FstOpsError::Operation {
                operation: "lattice cut",
                message: format!("position {position} does not fit in an i64"),
            })?;
            Ok(ffi::OutputAt { label, position })
        })
        .collect::<Result<Vec<_>, FstOpsError>>()?;
    openfst::initialize();
    // SAFETY: the pointer is to the FST `lattice` owns, valid for the borrow,
    // and the bridge only reads through it during the call.
    let raw = unsafe { ffi::without_output_at(lattice.as_raw_expanded_fst().cast(), &cuts) }
        .map_err(|exception| FstOpsError::exception("lattice cut", exception))?;
    adopt(raw, "lattice cut")
}

/// Each of `paths`, a path of a lattice read without its `markers` (output
/// labels that weigh nothing and say nothing), with the markers of its
/// cheapest derivation in `lattice`, the lattice with them, spliced in as
/// zero-weight `(0, marker)` arcs where they stand among its output labels;
/// its own arcs and its weight are kept. A derivation is any path of
/// `lattice` that reads the path's input labels and writes its output
/// labels with markers among them, however its arcs pair the two, so the
/// lattice may be optimized apart from the one the paths came from. `None`
/// for a path `lattice` does not derive.
pub fn with_markers(
    lattice: &(impl FstView + ?Sized),
    paths: &[Path],
    markers: &[i32],
) -> Result<Vec<Option<Path>>, FstOpsError> {
    const OPERATION: &str = "marker search";
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut set = ffi::PathSet {
        arcs: Vec::new(),
        path_offsets: vec![0],
        final_weights: Vec::new(),
    };
    for path in paths {
        set.arcs.extend(path.arcs.iter().map(|arc| ffi::Arc {
            ilabel: arc.ilabel,
            olabel: arc.olabel,
            weight: arc.weight,
            nextstate: 0,
        }));
        let offset = i64::try_from(set.arcs.len()).map_err(|_| FstOpsError::Operation {
            operation: OPERATION,
            message: "the paths have too many arcs".into(),
        })?;
        set.path_offsets.push(offset);
        // The search reads a path's arcs, not its weight; the weight kept is
        // the path's own.
        set.final_weights.push(0.0);
    }
    openfst::initialize();
    // SAFETY: the pointer is to the FST `lattice` owns, valid for the borrow,
    // and the bridge only reads through it during the call.
    let spliced =
        unsafe { ffi::splice_markers(lattice.as_raw_expanded_fst().cast(), &set, markers) }
            .map_err(|exception| FstOpsError::exception(OPERATION, exception))?;
    let marked = &spliced.paths;
    if spliced.derived.len() != paths.len() || marked.path_offsets.len() != paths.len() + 1 {
        return Err(FstOpsError::malformed(OPERATION, "path count"));
    }
    let mut out = Vec::with_capacity(paths.len());
    for (index, path) in paths.iter().enumerate() {
        if !spliced.derived[index] {
            out.push(None);
            continue;
        }
        let begin = usize::try_from(marked.path_offsets[index])
            .map_err(|_| FstOpsError::malformed(OPERATION, "negative offset"))?;
        let end = usize::try_from(marked.path_offsets[index + 1])
            .map_err(|_| FstOpsError::malformed(OPERATION, "negative offset"))?;
        let arcs = marked
            .arcs
            .get(begin..end)
            .ok_or_else(|| FstOpsError::malformed(OPERATION, "offset out of range"))?
            .iter()
            .map(|arc| Arc {
                ilabel: arc.ilabel,
                olabel: arc.olabel,
                weight: arc.weight,
            })
            .collect();
        out.push(Some(Path {
            arcs,
            weight: path.weight,
        }));
    }
    Ok(out)
}

/// Removes epsilon transitions (arcs with both labels epsilon) in place,
/// leaving the FST `openfst::Fst::rm_epsilon` leaves; an FST without
/// epsilons and without two arcs of a state alike is rewritten directly,
/// without OpenFST's epsilon closures.
pub fn rm_epsilon_fast(fst: &mut Fst) -> Result<(), FstOpsError> {
    openfst::initialize();
    // SAFETY: the pointer is to the VectorFst `fst` owns, valid for the
    // mutable borrow, and the bridge rewrites it in place and keeps no
    // reference.
    unsafe { ffi::rm_epsilon_fast(fst.as_raw_vector_fst_mut().cast()) }
        .map_err(|exception| FstOpsError::exception("epsilon removal", exception))
}

#[cfg(test)]
mod tests;
