//! The OpenFST backend, over the `openfst` crate and the normalizer's own
//! FST operations (`fst_ops`).

use std::path::Path as FilePath;

use openfst::{Far, Fst, FstView, SortOrder, SortedFst};

use crate::backend::{
    Arc, Archive, Backend, BackendError, Label, Lattice, NBestConfig, Path, Transducer,
};
use fst_ops::LookAheadFst;

#[allow(unsafe_code)]
#[deny(unsafe_op_in_unsafe_fn)]
pub(crate) mod fst_ops;
#[allow(unsafe_code)]
#[deny(unsafe_op_in_unsafe_fn)]
mod fst_ops_ffi;

fn failed(operation: &'static str, error: impl std::fmt::Display) -> BackendError {
    BackendError::Failed {
        operation,
        message: error.to_string(),
    }
}

/// The labels a lookahead composition reads ahead over as one run
/// ([`LookAheadFst::try_new`]): the bytes of ASCII letters and digits, a
/// Latin word or number, which the classifier reads byte by byte. Pruning
/// only: any set composes the same.
fn run_labels() -> Vec<i32> {
    (0u8..128)
        .filter(u8::is_ascii_alphanumeric)
        .map(i32::from)
        .collect()
}

/// Opens FARs with OpenFST.
#[derive(Debug, Default, Clone, Copy)]
pub struct OpenFstBackend;

impl Backend for OpenFstBackend {
    fn open(&self, path: &FilePath) -> Result<Box<dyn Archive>, BackendError> {
        let far = Far::open(path).map_err(|error| failed("FAR open", error))?;
        Ok(Box::new(OpenFstArchive { far }))
    }

    /// `Far::from_bytes`: an `sttable` archive from memory (the bytes are
    /// copied once; entries are read from the copy).
    fn open_bytes(&self, bytes: &[u8]) -> Result<Box<dyn Archive>, BackendError> {
        let far = Far::from_bytes(bytes).map_err(|error| failed("FAR open", error))?;
        Ok(Box::new(OpenFstArchive { far }))
    }
}

/// An open FAR.
pub struct OpenFstArchive {
    far: Far,
}

impl Archive for OpenFstArchive {
    fn entry_names(&self) -> Result<Vec<String>, BackendError> {
        self.far
            .entry_names()
            .map_err(|error| failed("FAR listing", error))
    }

    /// The entry sorted on input labels as the archive reads it (an entry
    /// stored sorted is not copied to sort it again).
    fn get(&self, key: &str) -> Result<Box<dyn Transducer>, BackendError> {
        let sorted = self
            .far
            .get_sorted(key, SortOrder::InputLabel)
            .map_err(|error| failed("FAR read", error))?;
        // A symbol table with a name that is not UTF-8 is an `openfst::Error::
        // InvalidUtf8 { what, bytes }` naming the label; the entry is added so
        // a grammar-open failure names both.
        let symbols = |side: &'static str, table: openfst::Result<Option<openfst::SymbolTable>>| {
            table
                .map(|table| {
                    table.map(|table| {
                        table
                            .iter()
                            .map(|(label, name)| (label.raw(), name.to_string()))
                            .collect::<Vec<_>>()
                    })
                })
                .map_err(|error| BackendError::Failed {
                    operation: "symbol table",
                    message: format!("entry {key:?}, {side} side: {error}"),
                })
        };
        let input_symbols = symbols("input", sorted.input_symbols())?;
        let output_symbols = symbols("output", sorted.output_symbols())?;
        let lookahead = LookAheadFst::try_new(&sorted, &run_labels())
            .map_err(|error| failed("lookahead FST", error))?;
        Ok(Box::new(OpenFstTransducer {
            fst: sorted,
            lookahead,
            input_symbols,
            output_symbols,
        }))
    }
}

/// One FAR entry, arc-sorted on the input side and shareable across threads,
/// with its lookahead form, which every composition uses.
pub struct OpenFstTransducer {
    fst: SortedFst,
    lookahead: LookAheadFst,
    input_symbols: Option<Vec<(Label, String)>>,
    output_symbols: Option<Vec<(Label, String)>>,
}

fn convert(path: &openfst::Path) -> Path {
    Path {
        arcs: path
            .trs()
            .iter()
            .map(|tr| Arc {
                ilabel: tr.ilabel.raw(),
                olabel: tr.olabel.raw(),
                weight: tr.weight.value(),
            })
            .collect(),
        weight: path.weight().value(),
    }
}

impl OpenFstTransducer {
    /// The linear input composed with this transducer (the lattice plain
    /// composition gives, built with lookahead).
    fn compose(&self, input: &[Label]) -> Result<Fst, BackendError> {
        fst_ops::compose_lookahead(input, &self.lookahead).map_err(|error| failed("compose", error))
    }
}

/// `RmEpsilon` then `ShortestPath(1)`, in place.
fn best_path(lattice: &mut Fst) -> Result<Option<Path>, BackendError> {
    lattice
        .rm_epsilon()
        .map_err(|error| failed("rm_epsilon", error))?;
    openfst::shortest_path(lattice)
        .map(|path| path.as_ref().map(convert))
        .map_err(|error| failed("shortest path", error))
}

/// One composed input. The n-best search reads the lattice as composed
/// (it prunes before removing epsilons) and is kept with the prune band and
/// state cap it was run with, so that a search of the lattice for more paths
/// determinizes it once; the best path is the kept search's, else the one of
/// a copy without epsilons.
struct OpenFstLattice {
    lattice: Fst,
    search: std::cell::RefCell<Option<(NBestConfig, openfst::NBestSearch)>>,
}

impl OpenFstLattice {
    fn new(lattice: Fst) -> Self {
        OpenFstLattice {
            lattice,
            search: Default::default(),
        }
    }
}

impl Lattice for OpenFstLattice {
    fn best_path(&self) -> Result<Option<Path>, BackendError> {
        match self.search.borrow().as_ref() {
            Some((_, search)) => search
                .best()
                .map(|path| path.as_ref().map(convert))
                .map_err(|error| failed("n-best one-best", error)),
            None => best_path(&mut self.lattice.clone()),
        }
    }

    fn n_best(&self, config: &NBestConfig) -> Result<Vec<Path>, BackendError> {
        if config.n == 0 {
            return Ok(Vec::new());
        }
        let mut kept = self.search.borrow_mut();
        let reusable = |(run, _): &(NBestConfig, _)| {
            NBestConfig {
                n: config.n,
                ..*run
            } == *config
        };
        if !kept.as_ref().is_some_and(reusable) {
            let mut options = openfst::NBestOptions::new().with_state_cap(config.state_cap);
            if let Some(band) = config.prune_band {
                options = options.with_prune_threshold(openfst::Weight::new(band));
            }
            let search = openfst::NBestSearch::try_new(&self.lattice, &options)
                .map_err(|error| failed("n-best", error))?;
            *kept = Some((*config, search));
        }
        let (_, search) = kept.as_ref().expect("a search was just kept");
        match search.paths(config.n) {
            Ok(paths) => Ok(paths.iter().map(convert).collect()),
            Err(openfst::Error::StateCapExceeded { cap, .. }) => {
                Err(BackendError::StateCapExceeded { cap })
            }
            Err(error) => Err(failed("n-best", error)),
        }
    }

    /// A copy of the lattice with those arcs left out, trimmed
    /// ([`fst_ops::without_output_at`]); `None` for a lattice with no start.
    fn without_output_at(
        &self,
        cuts: &[(Label, &[usize])],
        _cut: crate::classify::refusal::Cut,
    ) -> Result<Option<Box<dyn Lattice + '_>>, BackendError> {
        if self.lattice.start().is_none() {
            return Ok(None);
        }
        let cuts: Vec<(Label, usize)> = cuts
            .iter()
            .flat_map(|&(label, positions)| {
                positions.iter().map(move |&position| (label, position))
            })
            .collect();
        let cut = fst_ops::without_output_at(&self.lattice, &cuts)
            .map_err(|error| failed("lattice cut", error))?;
        Ok(Some(Box::new(OpenFstLattice::new(cut))))
    }

    fn with_markers(
        &self,
        paths: &[Path],
        markers: &[Label],
    ) -> Result<Vec<Option<Path>>, BackendError> {
        fst_ops::with_markers(&self.lattice, paths, markers)
            .map_err(|error| failed("marker search", error))
    }
}

impl Transducer for OpenFstTransducer {
    fn input_symbols(&self) -> Option<Vec<(Label, String)>> {
        self.input_symbols.clone()
    }

    fn output_symbols(&self) -> Option<Vec<(Label, String)>> {
        self.output_symbols.clone()
    }

    /// The composed input's own best path: no copy kept for an n-best search.
    fn best_path(&self, input: &[Label]) -> Result<Option<Path>, BackendError> {
        best_path(&mut self.compose(input)?)
    }

    fn lattice<'a>(&'a self, input: &[Label]) -> Result<Box<dyn Lattice + 'a>, BackendError> {
        Ok(Box::new(OpenFstLattice::new(self.compose(input)?)))
    }

    fn paths(&self, limit: usize) -> Result<Vec<Path>, BackendError> {
        let paths = openfst::enumerate_paths(&self.fst, Some(limit))
            .map_err(|error| failed("path enumeration", error))?;
        Ok(paths.iter().map(convert).collect())
    }
}

#[cfg(test)]
mod tests;
