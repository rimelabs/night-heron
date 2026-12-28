//! The cxx bridge to `bridge/fst_ops.cc`: the normalizer's own FST
//! operations over the OpenFST objects the `openfst` crate owns, crossed as
//! raw pointers. The safe API is [`super::fst_ops`].

#[cxx::bridge(namespace = "night_heron_fst_ops")]
pub(crate) mod bridge {
    /// One transition, as OpenFST stores it (`fst::StdArc`).
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Arc {
        ilabel: i32,
        olabel: i32,
        weight: f32,
        nextstate: i32,
    }

    /// Paths packed into flat arrays: path `p` is
    /// `arcs[path_offsets[p]..path_offsets[p + 1]]` with final weight
    /// `final_weights[p]`. `path_offsets` has one more entry than there are
    /// paths.
    #[derive(Clone, Debug, Default)]
    struct PathSet {
        arcs: Vec<Arc>,
        path_offsets: Vec<i64>,
        final_weights: Vec<f32>,
    }

    /// Paths with their markers spliced in, and per path whether the lattice
    /// derives it (`derived[p]` for path `p`); a path it does not derive comes
    /// back as it was.
    #[derive(Clone, Debug, Default)]
    struct SplicedPaths {
        paths: PathSet,
        derived: Vec<bool>,
    }

    /// An output label at an input position: the lattice arcs that write
    /// `label` from a state `position` input labels into the input are cut.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct OutputAt {
        label: i32,
        position: i64,
    }

    unsafe extern "C++" {
        include!("fst_ops.h");

        /// `fst::ExpandedFst<StdArc>`, the read-only FST the `openfst` crate
        /// hands out as a raw pointer.
        type StdExpandedFst;
        /// `fst::VectorFst<StdArc>`, the mutable FST the `openfst` crate hands
        /// out and adopts as a raw pointer.
        type StdVectorFst;
        /// An owned grammar prepared for `compose_lookahead`: an
        /// input-label-sorted `ConstFst<StdArc>` and what each state reads next.
        type LookAheadFstHandle;

        /// Prepares a copy of `fst`, which is only read during the call.
        unsafe fn fst_to_lookahead(
            fst: *const StdExpandedFst,
            run_labels: &[i32],
        ) -> Result<UniquePtr<LookAheadFstHandle>>;
        fn lookahead_fst_num_states(fst: &LookAheadFstHandle) -> i32;
        /// A `new`-allocated FST the caller owns.
        fn compose_lookahead(
            labels: &[i32],
            right: &LookAheadFstHandle,
        ) -> Result<*mut StdVectorFst>;
        /// A `new`-allocated FST the caller owns; `lattice` is only read.
        unsafe fn without_output_at(
            lattice: *const StdExpandedFst,
            cuts: &[OutputAt],
        ) -> Result<*mut StdVectorFst>;
        /// `lattice` is only read.
        unsafe fn splice_markers(
            lattice: *const StdExpandedFst,
            paths: &PathSet,
            markers: &[i32],
        ) -> Result<SplicedPaths>;
        /// Rewrites `fst` in place.
        unsafe fn rm_epsilon_fast(fst: *mut StdVectorFst) -> Result<()>;
        /// Adds an arc to `fst` with its labels as given, negative or not,
        /// which the `openfst` crate's labels cannot be; refuses a null `fst`
        /// and a state or target it does not have. Test input only.
        #[allow(dead_code)]
        unsafe fn add_raw_arc(
            fst: *mut StdVectorFst,
            state: i32,
            ilabel: i32,
            olabel: i32,
            weight: f32,
            nextstate: i32,
        ) -> Result<()>;
    }
}

pub(crate) use bridge::*;
