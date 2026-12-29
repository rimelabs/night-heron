//! An in-memory backend for tests: transducers are tables from exact input
//! label sequences to paths.

use std::collections::HashMap;
use std::path::Path as FilePath;
use std::sync::Arc as SharedArc;

use crate::backend::{
    Arc, Archive, Backend, BackendError, Label, Lattice, NBestConfig, Path, Transducer,
};

/// A function computing the paths for an input.
pub type PathFunction = SharedArc<dyn Fn(&[Label]) -> Vec<Path> + Send + Sync>;

/// A fake transducer: every input it knows maps to a list of paths, best
/// first; anything else has no path. A function can stand in for the table.
#[derive(Clone, Default)]
pub struct FakeTransducer {
    input_symbols: Option<Vec<(Label, String)>>,
    output_symbols: Option<Vec<(Label, String)>>,
    table: HashMap<Vec<Label>, Vec<Path>>,
    function: Option<PathFunction>,
    own_paths: Vec<Path>,
}

impl std::fmt::Debug for FakeTransducer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeTransducer")
            .field("entries", &self.table.len())
            .finish()
    }
}

impl FakeTransducer {
    /// An empty transducer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Attach symbol tables (the same on both sides).
    pub fn with_symbols(mut self, symbols: Vec<(Label, String)>) -> Self {
        self.input_symbols = Some(symbols.clone());
        self.output_symbols = Some(symbols);
        self
    }

    /// Map an input to its paths, best first.
    pub fn with_entry(mut self, input: Vec<Label>, paths: Vec<Path>) -> Self {
        self.table.insert(input, paths);
        self
    }

    /// Compute paths with a function (consulted when the table has no entry).
    pub fn with_function(
        mut self,
        function: impl Fn(&[Label]) -> Vec<Path> + Send + Sync + 'static,
    ) -> Self {
        self.function = Some(SharedArc::new(function));
        self
    }

    /// The transducer's own paths (for a data entry such as `ORDER`).
    pub fn with_own_paths(mut self, paths: Vec<Path>) -> Self {
        self.own_paths = paths;
        self
    }

    /// A linear acceptor of `bytes` (what `ORDER` is).
    pub fn acceptor(bytes: &[u8]) -> Self {
        let arcs = bytes
            .iter()
            .map(|byte| Arc {
                ilabel: Label::from(*byte),
                olabel: Label::from(*byte),
                weight: 0.0,
            })
            .collect();
        FakeTransducer::new().with_own_paths(vec![Path { arcs, weight: 0.0 }])
    }

    fn lookup(&self, input: &[Label]) -> Vec<Path> {
        if let Some(paths) = self.table.get(input) {
            return paths.clone();
        }
        match &self.function {
            Some(function) => function(input),
            None => Vec::new(),
        }
    }
}

impl Transducer for FakeTransducer {
    fn input_symbols(&self) -> Option<Vec<(Label, String)>> {
        self.input_symbols.clone()
    }

    fn output_symbols(&self) -> Option<Vec<(Label, String)>> {
        self.output_symbols.clone()
    }

    fn paths(&self, limit: usize) -> Result<Vec<Path>, BackendError> {
        Ok(self.own_paths.iter().take(limit).cloned().collect())
    }

    fn lattice<'a>(&'a self, input: &[Label]) -> Result<Box<dyn Lattice + 'a>, BackendError> {
        Ok(Box::new(FakeLattice(self.lookup(input))))
    }
}

/// The paths of one input through a fake transducer, which a cut filters.
pub struct FakeLattice(Vec<Path>);

impl Lattice for FakeLattice {
    fn best_path(&self) -> Result<Option<Path>, BackendError> {
        Ok(self
            .0
            .iter()
            .min_by(|a, b| a.weight.total_cmp(&b.weight))
            .cloned())
    }

    fn n_best(&self, config: &NBestConfig) -> Result<Vec<Path>, BackendError> {
        let mut paths = self.0.clone();
        paths.sort_by(|a, b| a.weight.total_cmp(&b.weight));
        if let (Some(best), Some(band)) = (paths.first().map(|p| p.weight), config.prune_band) {
            paths.retain(|path| path.weight - best <= band);
        }
        // Distinct label sequences, the best of each, as the trait promises;
        // an epsilon arc makes a path distinct, as the real search lists the
        // one-best again led by one.
        let mut seen = std::collections::HashSet::new();
        paths.retain(|path| {
            seen.insert(
                path.arcs
                    .iter()
                    .map(|arc| (arc.ilabel, arc.olabel))
                    .collect::<Vec<_>>(),
            )
        });
        paths.truncate(config.n);
        Ok(paths)
    }

    /// The paths that output no `label` at `positions`.
    fn without_output_at(
        &self,
        cuts: &[(Label, &[usize])],
        _cut: crate::classify::refusal::Cut,
    ) -> Result<Option<Box<dyn Lattice + '_>>, BackendError> {
        let kept = self
            .0
            .iter()
            .filter(|path| !cuts.iter().any(|(label, at)| path.outputs_at(*label, at)))
            .cloned()
            .collect();
        Ok(Some(Box::new(FakeLattice(kept))))
    }

    /// Each path with the markers of the first of the lattice's paths that
    /// reads its input labels and writes its output labels but for its
    /// markers, spliced in before the output label they precede (after the
    /// last) as arcs that read nothing and weigh nothing; the path's own arcs
    /// and weight kept. `None` for a path no path of the lattice is.
    fn with_markers(
        &self,
        paths: &[Path],
        markers: &[Label],
    ) -> Result<Vec<Option<Path>>, BackendError> {
        let said = |label: Label| label != 0 && !markers.contains(&label);
        let sides = |path: &Path| -> (Vec<Label>, Vec<Label>) {
            let side = |label: fn(&Arc) -> Label| {
                path.arcs
                    .iter()
                    .map(label)
                    .filter(|&label| label != 0)
                    .collect()
            };
            let (read, written): (Vec<Label>, Vec<Label>) =
                (side(|arc| arc.ilabel), side(|arc| arc.olabel));
            (
                read,
                written.into_iter().filter(|&label| said(label)).collect(),
            )
        };
        Ok(paths
            .iter()
            .map(|path| {
                let other = self.0.iter().find(|other| sides(other) == sides(path))?;
                // The markers before each output label of the path, and after
                // its last.
                let mut before = vec![Vec::new()];
                for arc in &other.arcs {
                    if said(arc.olabel) {
                        before.push(Vec::new());
                    } else if arc.olabel != 0 {
                        before.last_mut()?.push(Arc {
                            ilabel: 0,
                            olabel: arc.olabel,
                            weight: 0.0,
                        });
                    }
                }
                let mut before = before.into_iter();
                let mut arcs = Vec::new();
                for arc in &path.arcs {
                    if said(arc.olabel) {
                        arcs.extend(before.next()?);
                    }
                    arcs.push(*arc);
                }
                arcs.extend(before.next()?);
                Some(Path {
                    arcs,
                    weight: path.weight,
                })
            })
            .collect())
    }
}

/// A fake backend: it opens nothing.
#[derive(Default)]
pub struct FakeBackend;

impl FakeBackend {
    /// A backend that opens nothing.
    pub fn new() -> Self {
        Self
    }
}

impl Backend for FakeBackend {
    fn open(&self, path: &FilePath) -> Result<Box<dyn Archive>, BackendError> {
        Err(BackendError::Failed {
            operation: "FAR open",
            message: format!("no archive {:?}", path.to_string_lossy()),
        })
    }
}

#[cfg(test)]
mod tests;
