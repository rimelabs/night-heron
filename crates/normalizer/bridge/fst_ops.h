// The C++ half of the normalizer's FST operations: the lookahead composition
// of a linear input with a classifier, the lattice cut and marker search of
// the refusal and listing steps, and the fast epsilon removal of a composed
// lattice. Each takes the OpenFST objects the `openfst` crate owns through
// raw pointers and builds its result as a `VectorFst` that crate adopts.
//
// Every function checks OpenFST's `kError` property after each operation it
// runs and throws `std::runtime_error`, which cxx turns into `Result::Err`
// on the Rust side; an FST it is given is validated before it is read.

#ifndef NIGHT_HERON_NORMALIZER_BRIDGE_FST_OPS_H_
#define NIGHT_HERON_NORMALIZER_BRIDGE_FST_OPS_H_

#include <cstddef>
#include <cstdint>
#include <memory>
#include <unordered_map>
#include <vector>

#include "rust/cxx.h"

#include <fst/const-fst.h>
#include <fst/expanded-fst.h>
#include <fst/vector-fst.h>

namespace night_heron_fst_ops {

struct Arc;
struct PathSet;
struct SplicedPaths;
struct OutputAt;

using StdExpandedFst = fst::ExpandedFst<fst::StdArc>;
using StdVectorFst = fst::VectorFst<fst::StdArc>;

// A grammar prepared for composition with a linear input: the grammar as an
// input-label-sorted `ConstFst`, and per state what it can read next.
// `next_labels` holds, per state, a bit per input label (numbered densely in
// `label_bits`) the state reads after any run of input epsilons;
// `final_reach` whether a final state is reachable by input epsilons alone.
// A state with many input-epsilon arcs keeps, per label bit and for the end
// of the input (the last list), the indices of its epsilon arcs whose target
// can go on, in arc order. `next_characters` holds, per state, four words of
// bits, one per key of a multi-byte UTF-8 code point the state may read
// next after any run of input epsilons (a key per last two bytes: Arabic
// `ب` is D8 A8, key 0x28); every code point it reads has its key set.
// Immutable after construction.
struct LookAheadFstHandle {
  std::unique_ptr<fst::ConstFst<fst::StdArc>> fst;
  std::unordered_map<int32_t, int32_t> label_bits;
  size_t next_label_words = 0;
  std::vector<uint64_t> next_labels;
  std::vector<uint8_t> final_reach;
  std::vector<uint64_t> next_characters;
  // Per bit of `label_bits`, whether its label is one of the caller's run
  // labels (a word's letters and digits), read ahead as one run.
  std::vector<uint8_t> is_run;
  // Per state, the labels it reads next after a run of run labels, as bits
  // of `label_bits`, and whether such a run can take it to a final state.
  std::vector<uint64_t> run_labels;
  std::vector<uint8_t> run_final;
  // Per state, its place in `epsilon_index`, or -1 where it has none.
  std::vector<int32_t> epsilon_slot;
  std::vector<std::vector<std::vector<int32_t>>> epsilon_index;
};

std::unique_ptr<LookAheadFstHandle> fst_to_lookahead(
    const StdExpandedFst *fst, rust::Slice<const int32_t> run_labels);
int32_t lookahead_fst_num_states(const LookAheadFstHandle &fst);

// The functions returning `StdVectorFst *` return a `new`-allocated FST
// the caller owns.
StdVectorFst *compose_lookahead(rust::Slice<const int32_t> labels,
                                const LookAheadFstHandle &right);
StdVectorFst *without_output_at(const StdExpandedFst *lattice,
                                rust::Slice<const OutputAt> cuts);
SplicedPaths splice_markers(const StdExpandedFst *lattice,
                            const PathSet &paths,
                            rust::Slice<const int32_t> markers);
void rm_epsilon_fast(StdVectorFst *fst);
void add_raw_arc(StdVectorFst *fst, int32_t state, int32_t ilabel,
                 int32_t olabel, float weight, int32_t nextstate);

}  // namespace night_heron_fst_ops

#endif  // NIGHT_HERON_NORMALIZER_BRIDGE_FST_OPS_H_
