#include "fst_ops.h"

#include <algorithm>
#include <deque>
#include <limits>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

#include <fst/arcsort.h>
#include <fst/compose.h>
#include <fst/connect.h>
#include <fst/const-fst.h>
#include <fst/project.h>
#include <fst/properties.h>
#include <fst/rmepsilon.h>
#include <fst/shortest-path.h>

#include "night-heron-normalizer/src/openfst_backend/fst_ops_ffi.rs.h"

namespace night_heron_fst_ops {

using fst::StdArc;
using fst::TropicalWeight;

namespace {

constexpr size_t kInt32Max =
    static_cast<size_t>(std::numeric_limits<int32_t>::max());

[[noreturn]] void fail(const std::string &message) {
  throw std::runtime_error(message);
}

void check(const fst::Fst<StdArc> &fst, const char *operation) {
  if (fst.Properties(fst::kError, false) & fst::kError) {
    fail(std::string(operation) +
         " left the FST in the error state (OpenFST's message went to stderr)");
  }
}

// Fails unless `fst` is out of the error state, counts its states, has a
// start state that is `kNoStateId` or one of them, and has every arc lead
// to one of them: what every traversal below indexes by.
void validate(const StdExpandedFst &fst, const char *operation) {
  check(fst, operation);
  const auto states = fst.NumStates();
  if (states < 0) fail(std::string(operation) + ": negative state count");
  const auto start = fst.Start();
  if (start != fst::kNoStateId && (start < 0 || start >= states)) {
    fail(std::string(operation) + ": start state out of range");
  }
  for (int32_t state = 0; state < states; ++state) {
    for (fst::ArcIterator<StdExpandedFst> arcs(fst, state); !arcs.Done();
         arcs.Next()) {
      const auto next = arcs.Value().nextstate;
      if (next < 0 || next >= states) {
        fail(std::string(operation) +
             ": an arc to a state the FST does not have");
      }
    }
  }
}

Arc to_arc(const StdArc &arc) {
  Arc out;
  out.ilabel = arc.ilabel;
  out.olabel = arc.olabel;
  out.weight = arc.weight.Value();
  out.nextstate = arc.nextstate;
  return out;
}

// Depth-first enumeration of every path of an acyclic FST, in arc order,
// one entry per final state reached. Iterative so that long paths cannot
// overflow the stack. Fails on a start state or an arc target the FST does
// not have.
PathSet enumerate(const StdExpandedFst &fst, int32_t limit) {
  PathSet set;
  set.path_offsets.push_back(0);
  const auto start = fst.Start();
  if (start == fst::kNoStateId) return set;
  const auto states = fst.NumStates();
  if (start < 0 || start >= states) {
    fail("path enumeration: start state out of range");
  }

  struct Frame {
    int32_t state;
    size_t next_arc;
  };
  std::vector<Frame> stack;
  std::vector<StdArc> current;
  stack.push_back(Frame{start, 0});
  while (!stack.empty()) {
    Frame &frame = stack.back();
    if (frame.next_arc == 0) {
      const auto final_weight = fst.Final(frame.state);
      if (final_weight != TropicalWeight::Zero()) {
        set.arcs.reserve(set.arcs.size() + current.size());
        for (const auto &arc : current) set.arcs.push_back(to_arc(arc));
        set.path_offsets.push_back(static_cast<int64_t>(set.arcs.size()));
        set.final_weights.push_back(final_weight.Value());
        if (limit > 0 &&
            set.final_weights.size() >= static_cast<size_t>(limit)) {
          break;
        }
      }
    }
    fst::ArcIterator<StdExpandedFst> arcs(fst, frame.state);
    arcs.Seek(frame.next_arc);
    if (arcs.Done()) {
      stack.pop_back();
      if (!current.empty()) current.pop_back();
      continue;
    }
    const StdArc arc = arcs.Value();
    if (arc.nextstate < 0 || arc.nextstate >= states) {
      fail("path enumeration: an arc to a state the FST does not have");
    }
    ++frame.next_arc;
    current.push_back(arc);
    stack.push_back(Frame{arc.nextstate, 0});
  }
  return set;
}

// --- lookahead ----------------------------------------------------------------

// States with at least this many input-epsilon arcs get an epsilon index.
constexpr size_t kIndexedEpsilonArcs = 8;

bool can_read_label(const LookAheadFstHandle &grammar, int32_t state,
                    int32_t bit) {
  return (grammar.next_labels[static_cast<size_t>(state) *
                                  grammar.next_label_words +
                              bit / 64] >>
          (bit % 64)) &
         1;
}

bool can_read_after_run(const LookAheadFstHandle &grammar, int32_t state,
                        int32_t bit) {
  return (grammar.run_labels[static_cast<size_t>(state) *
                                 grammar.next_label_words +
                             bit / 64] >>
          (bit % 64)) &
         1;
}

// Whether a label, by its bit in `label_bits`, is one of the grammar's run
// labels (`fst_to_lookahead`): a composition target must read the whole run
// of them ahead and then the label after it, or, where the run ends the
// input, reach a final state.
bool is_run_label(const LookAheadFstHandle &grammar, int32_t bit) {
  return grammar.is_run[static_cast<size_t>(bit)] != 0;
}

// The 64-bit words of a state's code point keys.
constexpr size_t kNextCharacterWords = 4;

// The length of the UTF-8 sequence a lead byte opens (2, 3 or 4); 0 for a
// continuation byte (0x80 to 0xBF); 1 for anything else.
int32_t utf8_sequence_length(int32_t lead_byte) {
  if (lead_byte >= 0x80 && lead_byte < 0xC0) return 0;
  if (lead_byte >= 0xC2 && lead_byte < 0xE0) return 2;
  if (lead_byte >= 0xE0 && lead_byte < 0xF0) return 3;
  if (lead_byte >= 0xF0 && lead_byte < 0xF5) return 4;
  return 1;
}

// A multi-byte character's key, from its last two bytes: the low two bits
// of the second-to-last byte, then the low six of the last. Arabic letters
// (U+0600 to U+06FF) and Devanagari ones (U+0900 to U+097F) have a key each.
int32_t character_key(int32_t second_to_last_byte, int32_t last_byte) {
  return (second_to_last_byte & 3) << 6 | (last_byte & 0x3F);
}

bool can_read_character(const LookAheadFstHandle &grammar, int32_t state,
                        int32_t key) {
  return (grammar.next_characters[static_cast<size_t>(state) *
                                      kNextCharacterWords +
                                  key / 64] >>
          (key % 64)) &
         1;
}

// Open addressing map from (input position, grammar state) to the
// composition's state id.
class TupleIds {
 public:
  TupleIds() : keys_(1 << 12, kEmpty), ids_(1 << 12, -1) {}

  // The tuple's id, inserting it with `next` when it is new.
  std::pair<int32_t, bool> Insert(uint64_t key, int32_t next) {
    if ((size_ + 1) * 2 > keys_.size()) Grow();
    size_t slot = Slot(key);
    while (keys_[slot] != kEmpty) {
      if (keys_[slot] == key) return {ids_[slot], false};
      slot = (slot + 1) & (keys_.size() - 1);
    }
    keys_[slot] = key;
    ids_[slot] = next;
    ++size_;
    return {next, true};
  }

 private:
  static constexpr uint64_t kEmpty = ~uint64_t{0};

  size_t Slot(uint64_t key) const {
    key ^= key >> 33;
    key *= 0xff51afd7ed558ccdULL;
    key ^= key >> 33;
    return key & (keys_.size() - 1);
  }

  void Grow() {
    std::vector<uint64_t> keys(keys_.size() * 2, kEmpty);
    std::vector<int32_t> ids(keys.size(), -1);
    keys.swap(keys_);
    ids.swap(ids_);
    for (size_t old = 0; old < keys.size(); ++old) {
      if (keys[old] == kEmpty) continue;
      size_t slot = Slot(keys[old]);
      while (keys_[slot] != kEmpty) slot = (slot + 1) & (keys_.size() - 1);
      keys_[slot] = keys[old];
      ids_[slot] = ids[old];
    }
  }

  std::vector<uint64_t> keys_;
  std::vector<int32_t> ids_;
  size_t size_ = 0;
};

}  // namespace

// `ILabelCompare` orders a negative input label before epsilon, so every
// scan of a state's input-epsilon arcs below steps over negative labels and
// stops at the first positive one.
std::unique_ptr<LookAheadFstHandle> fst_to_lookahead(
    const StdExpandedFst *fst, rust::Slice<const int32_t> run_labels) {
  if (fst == nullptr) fail("lookahead FST construction: null FST");
  validate(*fst, "lookahead FST construction");
  auto handle = std::make_unique<LookAheadFstHandle>();
  if (fst->Properties(fst::kILabelSorted, false) & fst::kILabelSorted) {
    handle->fst = std::make_unique<fst::ConstFst<StdArc>>(*fst);
  } else {
    StdVectorFst sorted(*fst);
    fst::ArcSort(&sorted, fst::ILabelCompare<StdArc>());
    check(sorted, "lookahead arc sort");
    handle->fst = std::make_unique<fst::ConstFst<StdArc>>(sorted);
  }
  check(*handle->fst, "lookahead ConstFst conversion");
  const auto &grammar = *handle->fst;
  const size_t states = grammar.NumStates();
  using Arcs = fst::ArcIterator<fst::ConstFst<StdArc>>;
  for (size_t state = 0; state < states; ++state) {
    for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
      const auto label = arcs.Value().ilabel;
      if (label != 0) {
        handle->label_bits.emplace(label, handle->label_bits.size());
      }
    }
  }
  if (handle->label_bits.size() > kInt32Max) {
    fail("lookahead FST construction: too many distinct input labels");
  }
  // A run label the grammar never reads takes no bit: no input reading it
  // composes.
  handle->is_run.assign(handle->label_bits.size(), 0);
  for (const auto label : run_labels) {
    const auto found = handle->label_bits.find(label);
    if (found != handle->label_bits.end()) handle->is_run[found->second] = 1;
  }
  const size_t words = handle->label_bits.size() / 64 + 1;
  handle->next_label_words = words;
  handle->next_labels.assign(states * words, 0);
  handle->final_reach.assign(states, 0);
  for (size_t state = 0; state < states; ++state) {
    if (grammar.Final(state) != TropicalWeight::Zero()) {
      handle->final_reach[state] = 1;
    }
    for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
      const auto label = arcs.Value().ilabel;
      if (label == 0) continue;
      const auto bit = handle->label_bits.at(label);
      handle->next_labels[state * words + bit / 64] |= uint64_t{1}
                                                       << (bit % 64);
    }
  }
  // Close over input epsilons with a worklist: a state whose sets grow is
  // queued, and only the sources of its input epsilon arcs are revisited. A
  // state's sets grow at most once per label bit and once for final reach,
  // whatever the order of its numbering.
  std::vector<size_t> source_offsets(states + 1, 0);
  for (size_t state = 0; state < states; ++state) {
    for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
      const auto &arc = arcs.Value();
      if (arc.ilabel < 0) continue;
      if (arc.ilabel > 0) break;
      ++source_offsets[arc.nextstate + 1];
    }
  }
  for (size_t state = 0; state < states; ++state) {
    source_offsets[state + 1] += source_offsets[state];
  }
  std::vector<int32_t> epsilon_sources(source_offsets[states]);
  {
    std::vector<size_t> fill(source_offsets.begin(), source_offsets.end() - 1);
    for (size_t state = 0; state < states; ++state) {
      for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
        const auto &arc = arcs.Value();
        if (arc.ilabel < 0) continue;
        if (arc.ilabel > 0) break;
        epsilon_sources[fill[arc.nextstate]++] = static_cast<int32_t>(state);
      }
    }
  }
  // Merges what a state reads into each state that reaches it by an arc of
  // `offsets` and `sources` (per target, the sources of its arcs), until
  // nothing grows; `merge(source, target)` merges one state's sets into
  // another's and says whether they grew.
  const auto close_over = [&](const std::vector<size_t> &offsets,
                              const std::vector<int32_t> &sources,
                              const auto &merge) {
    std::vector<int32_t> pending(states);
    for (size_t state = 0; state < states; ++state) {
      pending[state] = static_cast<int32_t>(state);
    }
    std::vector<uint8_t> queued(states, 1);
    while (!pending.empty()) {
      const size_t target = pending.back();
      pending.pop_back();
      queued[target] = 0;
      for (size_t index = offsets[target]; index < offsets[target + 1];
           ++index) {
        const size_t source = sources[index];
        if (merge(source, target) && !queued[source]) {
          queued[source] = 1;
          pending.push_back(static_cast<int32_t>(source));
        }
      }
    }
  };
  const auto close_over_epsilons = [&](const auto &merge) {
    close_over(source_offsets, epsilon_sources, merge);
  };
  // ORs a target's `width` words of `sets` into the source's.
  const auto merge_words = [](std::vector<uint64_t> &sets, size_t width,
                              size_t source, size_t target) {
    bool changed = false;
    for (size_t word = 0; word < width; ++word) {
      auto &mine = sets[source * width + word];
      const auto merged = mine | sets[target * width + word];
      changed |= merged != mine;
      mine = merged;
    }
    return changed;
  };
  close_over_epsilons([&](size_t source, size_t target) {
    bool changed = merge_words(handle->next_labels, words, source, target);
    if (handle->final_reach[target] && !handle->final_reach[source]) {
      handle->final_reach[source] = 1;
      changed = true;
    }
    return changed;
  });
  // What each state reads after a run of word labels: its own next labels
  // and those of every state a run of word labels or input epsilons reaches.
  handle->run_labels = handle->next_labels;
  handle->run_final = handle->final_reach;
  {
    std::vector<size_t> run_offsets(states + 1, 0);
    for (size_t state = 0; state < states; ++state) {
      for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
        const auto &arc = arcs.Value();
        if (arc.ilabel == 0 ||
            is_run_label(*handle, handle->label_bits.at(arc.ilabel))) {
          ++run_offsets[arc.nextstate + 1];
        }
      }
    }
    for (size_t state = 0; state < states; ++state) {
      run_offsets[state + 1] += run_offsets[state];
    }
    std::vector<int32_t> run_sources(run_offsets[states]);
    std::vector<size_t> fill(run_offsets.begin(), run_offsets.end() - 1);
    for (size_t state = 0; state < states; ++state) {
      for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
        const auto &arc = arcs.Value();
        if (arc.ilabel == 0 ||
            is_run_label(*handle, handle->label_bits.at(arc.ilabel))) {
          run_sources[fill[arc.nextstate]++] = static_cast<int32_t>(state);
        }
      }
    }
    close_over(run_offsets, run_sources, [&](size_t source, size_t target) {
      bool changed = merge_words(handle->run_labels, words, source, target);
      if (handle->run_final[target] && !handle->run_final[source]) {
        handle->run_final[source] = 1;
        changed = true;
      }
      return changed;
    });
  }
  // The code points each state reads next, as the keys of their last two
  // bytes (`character_key`). `continuations` holds per state the
  // continuation bytes it reads next, a bit per byte below 0xC0; `pairs` the
  // keys of a byte then a continuation byte, from which a three-byte
  // sequence's key is read after its lead byte.
  std::vector<uint64_t> continuations(states, 0);
  for (int32_t byte = 0x80; byte < 0xC0; ++byte) {
    const auto found = handle->label_bits.find(byte);
    if (found == handle->label_bits.end()) continue;
    for (size_t state = 0; state < states; ++state) {
      if (can_read_label(*handle, state, found->second)) {
        continuations[state] |= uint64_t{1} << (byte - 0x80);
      }
    }
  }
  std::vector<uint64_t> pairs(states * kNextCharacterWords, 0);
  auto &next_characters = handle->next_characters;
  next_characters.assign(states * kNextCharacterWords, 0);
  for (size_t state = 0; state < states; ++state) {
    for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
      const auto &arc = arcs.Value();
      const auto length = utf8_sequence_length(arc.ilabel);
      if (length == 0) {
        pairs[state * kNextCharacterWords + (arc.ilabel & 3)] |=
            continuations[arc.nextstate];
      } else if (length == 2) {
        next_characters[state * kNextCharacterWords + (arc.ilabel & 3)] |=
            continuations[arc.nextstate];
      }
    }
  }
  close_over_epsilons([&](size_t source, size_t target) {
    return merge_words(pairs, kNextCharacterWords, source, target);
  });
  for (size_t state = 0; state < states; ++state) {
    for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
      const auto &arc = arcs.Value();
      const auto length = utf8_sequence_length(arc.ilabel);
      for (size_t word = 0; word < kNextCharacterWords; ++word) {
        // A state that reads a four-byte sequence (an emoji) may read any
        // key: such a sequence is not looked ahead to past its lead byte.
        next_characters[state * kNextCharacterWords + word] |=
            length == 3   ? pairs[arc.nextstate * kNextCharacterWords + word]
            : length == 4 ? ~uint64_t{0}
                          : 0;
      }
    }
  }
  close_over_epsilons([&](size_t source, size_t target) {
    return merge_words(next_characters, kNextCharacterWords, source, target);
  });
  const auto bits = static_cast<int32_t>(handle->label_bits.size());
  handle->epsilon_slot.assign(states, -1);
  for (size_t state = 0; state < states; ++state) {
    size_t epsilons = 0;
    for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next()) {
      const auto label = arcs.Value().ilabel;
      if (label < 0) continue;
      if (label > 0) break;
      ++epsilons;
    }
    if (epsilons < kIndexedEpsilonArcs) continue;
    handle->epsilon_slot[state] =
        static_cast<int32_t>(handle->epsilon_index.size());
    auto &index = handle->epsilon_index.emplace_back();
    index.assign(bits + 1, {});
    // `position` is the arc's index among all of the state's arcs, which
    // the composition seeks to.
    int32_t position = 0;
    for (Arcs arcs(grammar, state); !arcs.Done(); arcs.Next(), ++position) {
      const auto &arc = arcs.Value();
      if (arc.ilabel < 0) continue;
      if (arc.ilabel > 0) break;
      for (int32_t bit = 0; bit < bits; ++bit) {
        if (can_read_label(*handle, arc.nextstate, bit)) {
          index[bit].push_back(position);
        }
      }
      if (handle->final_reach[arc.nextstate]) index[bits].push_back(position);
    }
  }
  return handle;
}

int32_t lookahead_fst_num_states(const LookAheadFstHandle &fst) {
  return fst.fst->NumStates();
}

// Composition of a linear acceptor with the grammar, state by state as
// OpenFST's `Compose` discovers them: a state (position, grammar state)
// takes the grammar's input-epsilon arcs, then the arcs reading the input
// label at the position, in the grammar's arc order, and new states are
// numbered as their first arc reaches them. A target that cannot read the
// next input label, or the whole UTF-8 code point it opens (as far as its
// key tells), or the run of run labels ahead and the label after it
// (`is_run_label`), or at the end reach a final state, is never created: it
// could not reach a final state. The states that remain without a path to a
// final state are removed at the end, keeping the order of the rest, as
// `Connect` does. The result, with the grammar's output symbols, is then
// the FST `Compose` returns.
StdVectorFst *compose_lookahead(rust::Slice<const int32_t> labels,
                                const LookAheadFstHandle &right) {
  if (labels.size() > kInt32Max) fail("lookahead compose: input too long");
  const auto &grammar = *right.fst;
  auto out = std::make_unique<StdVectorFst>();
  // `Compose` takes the output symbols of its right operand (the linear
  // input on the left has no symbols), empty result or not.
  out->SetOutputSymbols(grammar.OutputSymbols());
  const auto length = static_cast<int32_t>(labels.size());
  const auto end_bit = static_cast<int32_t>(right.label_bits.size());
  std::vector<int32_t> bits(length);
  for (int32_t position = 0; position < length; ++position) {
    const auto found = right.label_bits.find(labels[position]);
    // A label the grammar never reads: nothing is accepted.
    if (found == right.label_bits.end()) return out.release();
    bits[position] = found->second;
  }
  // The key of the code point each position opens (`character_key`), or -1
  // where it opens none or a malformed one.
  std::vector<int32_t> keys(length, -1);
  for (int32_t position = 0; position < length; ++position) {
    const auto bytes = utf8_sequence_length(labels[position]);
    if (bytes < 2 || position + bytes > length) continue;
    bool whole = true;
    for (int32_t next = position + 1; next < position + bytes; ++next) {
      whole &= utf8_sequence_length(labels[next]) == 0;
    }
    if (whole) {
      keys[position] = character_key(labels[position + bytes - 2],
                                     labels[position + bytes - 1]);
    }
  }
  const auto reads_code_point = [&](int32_t position, int32_t state) {
    return position == length || keys[position] < 0 ||
           can_read_character(right, state, keys[position]);
  };
  // Where the run of word labels (`is_run_label`) from each position ends.
  std::vector<int32_t> run_end(length + 1, length);
  for (int32_t position = length - 1; position >= 0; --position) {
    run_end[position] = is_run_label(right, bits[position])
                            ? run_end[position + 1]
                            : position;
  }
  const auto reads_run = [&](int32_t position, int32_t state) {
    const auto end = run_end[position];
    return end == length ? right.run_final[state] != 0
                         : can_read_after_run(right, state, bits[end]);
  };
  const auto admissible = [&](int32_t position, int32_t state) {
    return position < length ? can_read_label(right, state, bits[position]) &&
                                   reads_code_point(position, state) &&
                                   reads_run(position, state)
                             : right.final_reach[state] != 0;
  };
  const auto start = grammar.Start();
  if (start != fst::kNoStateId &&
      (start < 0 || start >= grammar.NumStates())) {
    fail("lookahead compose: grammar start state out of range");
  }
  if (start == fst::kNoStateId || !admissible(0, start)) {
    return out.release();
  }
  TupleIds ids;
  std::vector<std::pair<int32_t, int32_t>> tuples;
  std::vector<StdArc> arcs;
  std::vector<size_t> offsets;
  const auto id_of = [&](int32_t position, int32_t state) {
    if (tuples.size() > kInt32Max) {
      fail("lookahead compose: too many states");
    }
    const uint64_t key = (static_cast<uint64_t>(position) << 32) |
                         static_cast<uint32_t>(state);
    const auto [id, inserted] =
        ids.Insert(key, static_cast<int32_t>(tuples.size()));
    if (inserted) tuples.emplace_back(position, state);
    return id;
  };
  id_of(0, start);
  for (size_t id = 0; id < tuples.size(); ++id) {
    offsets.push_back(arcs.size());
    const auto [position, state] = tuples[id];
    fst::ArcIterator<fst::ConstFst<StdArc>> iterator(grammar, state);
    const size_t count = grammar.NumArcs(state);
    const auto arc_at = [&](size_t index) -> const StdArc & {
      iterator.Seek(index);
      return iterator.Value();
    };
    // The first arc whose input label is not below `label`.
    const auto lower_bound = [&](size_t low, int32_t label) {
      size_t high = count;
      while (low < high) {
        const size_t middle = (low + high) / 2;
        if (arc_at(middle).ilabel < label) {
          low = middle + 1;
        } else {
          high = middle;
        }
      }
      return low;
    };
    // The input-epsilon arcs: those of the index where the state has one,
    // else the arcs with label 0, which `ILabelCompare` puts after any
    // negative label.
    const auto slot = right.epsilon_slot[state];
    if (slot >= 0) {
      for (const auto index : right.epsilon_index[slot][position < length
                                                            ? bits[position]
                                                            : end_bit]) {
        const auto &arc = arc_at(index);
        if (!reads_code_point(position, arc.nextstate) ||
            (position < length && !reads_run(position, arc.nextstate))) {
          continue;
        }
        const auto target = id_of(position, arc.nextstate);
        arcs.emplace_back(0, arc.olabel, arc.weight, target);
      }
    } else {
      for (size_t index = lower_bound(0, 0); index < count; ++index) {
        const auto &arc = arc_at(index);
        if (arc.ilabel != 0) break;
        if (!admissible(position, arc.nextstate)) continue;
        const auto target = id_of(position, arc.nextstate);
        arcs.emplace_back(0, arc.olabel, arc.weight, target);
      }
    }
    if (position < length) {
      const auto label = labels[position];
      for (size_t index = lower_bound(0, label); index < count; ++index) {
        const auto &arc = arc_at(index);
        if (arc.ilabel != label) break;
        if (!admissible(position + 1, arc.nextstate)) continue;
        const auto target = id_of(position + 1, arc.nextstate);
        arcs.emplace_back(label, arc.olabel, arc.weight, target);
      }
    }
  }
  offsets.push_back(arcs.size());
  const size_t states = tuples.size();
  const auto final_weight = [&](size_t id) {
    return tuples[id].first == length ? grammar.Final(tuples[id].second)
                                      : TropicalWeight::Zero();
  };
  // Coaccessible states, by a reverse search from the final ones.
  std::vector<size_t> reverse_offsets(states + 1, 0);
  for (const auto &arc : arcs) ++reverse_offsets[arc.nextstate + 1];
  for (size_t id = 0; id < states; ++id) {
    reverse_offsets[id + 1] += reverse_offsets[id];
  }
  std::vector<int32_t> sources(arcs.size());
  {
    std::vector<size_t> fill(reverse_offsets.begin(),
                             reverse_offsets.end() - 1);
    for (size_t id = 0; id < states; ++id) {
      for (size_t index = offsets[id]; index < offsets[id + 1]; ++index) {
        sources[fill[arcs[index].nextstate]++] = static_cast<int32_t>(id);
      }
    }
  }
  std::vector<uint8_t> live(states, 0);
  std::vector<int32_t> stack;
  for (size_t id = 0; id < states; ++id) {
    if (final_weight(id) != TropicalWeight::Zero()) {
      live[id] = 1;
      stack.push_back(static_cast<int32_t>(id));
    }
  }
  while (!stack.empty()) {
    const auto id = stack.back();
    stack.pop_back();
    for (size_t index = reverse_offsets[id]; index < reverse_offsets[id + 1];
         ++index) {
      if (!live[sources[index]]) {
        live[sources[index]] = 1;
        stack.push_back(sources[index]);
      }
    }
  }
  if (!live[0]) return out.release();
  std::vector<int32_t> renumbered(states, -1);
  int32_t kept = 0;
  for (size_t id = 0; id < states; ++id) {
    if (live[id]) renumbered[id] = kept++;
  }
  out->ReserveStates(kept);
  for (int32_t id = 0; id < kept; ++id) out->AddState();
  out->SetStart(0);
  for (size_t id = 0; id < states; ++id) {
    if (!live[id]) continue;
    const auto state = renumbered[id];
    out->SetFinal(state, final_weight(id));
    out->ReserveArcs(state, offsets[id + 1] - offsets[id]);
    for (size_t index = offsets[id]; index < offsets[id + 1]; ++index) {
      const auto &arc = arcs[index];
      if (!live[arc.nextstate]) continue;
      out->AddArc(state, StdArc(arc.ilabel, arc.olabel, arc.weight,
                                renumbered[arc.nextstate]));
    }
  }
  check(*out, "lookahead compose");
  return out.release();
}

// --- lattice cut --------------------------------------------------------------

// The lattice of a linear input, where each state is a number of input
// labels into the input (every path to it reads as many), without the arcs
// that write one of `cuts`' labels from a state at its position, connected.
// The copy keeps the lattice's symbol tables. Fails on an arc to a state
// the lattice does not have, and on a state two paths reach at different
// positions: no lattice of a linear input.
StdVectorFst *without_output_at(const StdExpandedFst *lattice,
                                rust::Slice<const OutputAt> cuts) {
  if (lattice == nullptr) fail("lattice cut: null lattice");
  validate(*lattice, "lattice cut");
  auto out = std::make_unique<StdVectorFst>(*lattice);
  check(*out, "lattice cut");
  const auto start = out->Start();
  if (start == fst::kNoStateId) return out.release();
  const auto states = out->NumStates();
  if (start < 0 || start >= states) {
    fail("lattice cut: start state out of range");
  }
  std::vector<std::pair<int32_t, int64_t>> cut;
  for (const auto &at : cuts) cut.emplace_back(at.label, at.position);
  std::sort(cut.begin(), cut.end());
  std::vector<int64_t> position(states, -1);
  position[start] = 0;
  std::deque<int32_t> queue{start};
  std::vector<StdArc> kept;
  while (!queue.empty()) {
    const auto state = queue.front();
    queue.pop_front();
    const auto at = position[state];
    kept.clear();
    bool cut_here = false;
    for (fst::ArcIterator<StdVectorFst> arcs(*out, state); !arcs.Done();
         arcs.Next()) {
      const auto &arc = arcs.Value();
      if (arc.nextstate < 0 || arc.nextstate >= states) {
        fail("lattice cut: an arc to a state the lattice does not have");
      }
      const auto next_at = at + (arc.ilabel != 0 ? 1 : 0);
      if (position[arc.nextstate] < 0) {
        position[arc.nextstate] = next_at;
        queue.push_back(arc.nextstate);
      } else if (position[arc.nextstate] != next_at) {
        fail("lattice cut: a state read at two input positions");
      }
      if (std::binary_search(cut.begin(), cut.end(),
                             std::make_pair(arc.olabel, at))) {
        cut_here = true;
      } else {
        kept.push_back(arc);
      }
    }
    if (cut_here) {
      out->DeleteArcs(state);
      for (const auto &arc : kept) out->AddArc(state, arc);
    }
  }
  fst::Connect(out.get());
  check(*out, "lattice cut");
  return out.release();
}

// --- marker search ------------------------------------------------------------

SplicedPaths splice_markers(const StdExpandedFst *lattice,
                            const PathSet &paths,
                            rust::Slice<const int32_t> markers) {
  if (lattice == nullptr) fail("marker search: null lattice");
  validate(*lattice, "marker search");
  // The offsets partition the arcs, one final weight per path.
  const auto &offsets = paths.path_offsets;
  if (offsets.empty() || offsets.front() != 0 ||
      offsets.back() != static_cast<int64_t>(paths.arcs.size()) ||
      offsets.size() != paths.final_weights.size() + 1 ||
      !std::is_sorted(offsets.begin(), offsets.end())) {
    fail("marker search: the path offsets do not partition the arcs");
  }
  std::vector<int32_t> sorted(markers.begin(), markers.end());
  std::sort(sorted.begin(), sorted.end());
  const auto is_marker = [&](int32_t label) {
    return label != 0 &&
           std::binary_search(sorted.begin(), sorted.end(), label);
  };
  // The markers the lattice writes, which a derivation may read anywhere
  // among a path's output labels.
  std::vector<int32_t> written;
  for (fst::StateIterator<StdExpandedFst> states(*lattice); !states.Done();
       states.Next()) {
    for (fst::ArcIterator<StdExpandedFst> arcs(*lattice, states.Value());
         !arcs.Done(); arcs.Next()) {
      if (is_marker(arcs.Value().olabel)) {
        written.push_back(arcs.Value().olabel);
      }
    }
  }
  std::sort(written.begin(), written.end());
  written.erase(std::unique(written.begin(), written.end()), written.end());
  StdVectorFst by_input(*lattice);
  fst::ArcSort(&by_input, fst::ILabelCompare<StdArc>());
  check(by_input, "marker search arc sort");
  // The output side of the lattice's derivations of `read`, the input the
  // last path read, kept while the next path reads the same.
  std::vector<int32_t> read;
  StdVectorFst outputs;
  bool outputs_built = false;
  SplicedPaths out;
  out.paths.path_offsets.push_back(0);
  for (size_t path = 0; path + 1 < paths.path_offsets.size(); ++path) {
    const auto begin = static_cast<size_t>(paths.path_offsets[path]);
    const auto end = static_cast<size_t>(paths.path_offsets[path + 1]);
    std::vector<int32_t> input;
    std::vector<int32_t> output;
    for (size_t index = begin; index < end; ++index) {
      const auto &arc = paths.arcs[index];
      if (arc.ilabel != 0) input.push_back(arc.ilabel);
      if (arc.olabel != 0 && !is_marker(arc.olabel)) {
        output.push_back(arc.olabel);
      }
    }
    // The linear FSTs below number their states by position, one past
    // the last label.
    if (input.size() > kInt32Max - 1 || output.size() > kInt32Max - 1) {
      fail("marker search: path too long");
    }
    if (!outputs_built || input != read) {
      StdVectorFst linear;
      linear.ReserveStates(input.size() + 1);
      linear.SetStart(linear.AddState());
      for (size_t step = 0; step < input.size(); ++step) {
        linear.AddState();
        linear.AddArc(static_cast<int32_t>(step),
                      StdArc(input[step], input[step], TropicalWeight::One(),
                             static_cast<int32_t>(step + 1)));
      }
      linear.SetFinal(static_cast<int32_t>(input.size()));
      fst::Compose(linear, by_input, &outputs);
      check(outputs, "marker search input compose");
      fst::Project(&outputs, fst::ProjectType::OUTPUT);
      check(outputs, "marker search input project");
      read = std::move(input);
      outputs_built = true;
    }
    // The path's output labels, in order, with any of the markers before
    // each and after the last.
    StdVectorFst pattern;
    pattern.ReserveStates(output.size() + 1);
    pattern.SetStart(pattern.AddState());
    for (size_t step = 0; step <= output.size(); ++step) {
      const auto state = static_cast<int32_t>(step);
      for (const auto marker : written) {
        pattern.AddArc(state,
                       StdArc(marker, marker, TropicalWeight::One(), state));
      }
      if (step == output.size()) break;
      pattern.AddState();
      pattern.AddArc(state, StdArc(output[step], output[step],
                                   TropicalWeight::One(), state + 1));
    }
    pattern.SetFinal(static_cast<int32_t>(output.size()));
    fst::ArcSort(&pattern, fst::ILabelCompare<StdArc>());
    check(pattern, "marker search pattern arc sort");
    StdVectorFst composed;
    fst::Compose(outputs, pattern, &composed);
    check(composed, "marker search compose");
    StdVectorFst best;
    fst::ShortestPath(composed, &best, 1);
    check(best, "marker search shortest path");
    const bool derived = best.Start() != fst::kNoStateId;
    // The markers before each of the path's output labels, and after its
    // last.
    std::vector<std::vector<int32_t>> before(output.size() + 1);
    if (derived) {
      size_t step = 0;
      for (const auto &arc : enumerate(best, 1).arcs) {
        if (is_marker(arc.olabel)) {
          before[step].push_back(arc.olabel);
        } else if (arc.olabel != 0) {
          ++step;
        }
      }
    }
    size_t step = 0;
    for (size_t index = begin; index <= end; ++index) {
      const bool at_output = index == end ||
                             (paths.arcs[index].olabel != 0 &&
                              !is_marker(paths.arcs[index].olabel));
      if (at_output) {
        for (const auto marker : before[step]) {
          out.paths.arcs.push_back(Arc{0, marker, 0.0f, 0});
        }
        ++step;
      }
      if (index < end) out.paths.arcs.push_back(paths.arcs[index]);
    }
    out.paths.path_offsets.push_back(
        static_cast<int64_t>(out.paths.arcs.size()));
    out.paths.final_weights.push_back(paths.final_weights[path]);
    out.derived.push_back(derived);
  }
  return out;
}

// --- epsilon removal ----------------------------------------------------------

namespace {

// A state with more arcs than this is not scanned for arcs alike; its FST
// takes OpenFST's `RmEpsilon`.
constexpr size_t kDuplicateScanArcs = 32;

}  // namespace

// `fst::RmEpsilon`. On an FST with no epsilon arcs and no two arcs of a
// state alike (a lattice composed with an epsilon-free grammar), what
// RmEpsilon changes is each state's arcs, put in reverse order, the property
// bits and a `Connect`; that is done here directly, several times faster
// than its epsilon closures, and the FST is the one RmEpsilon gives. Any
// other FST, and one with a state of more arcs than the scan for arcs alike
// is bounded to, takes RmEpsilon itself.
void rm_epsilon_fast(StdVectorFst *fst) {
  if (fst == nullptr) fail("epsilon removal: null FST");
  check(*fst, "epsilon removal");
  const auto start = fst->Start();
  if (start == fst::kNoStateId) return;
  const auto states = fst->NumStates();
  if (start < 0 || start >= states) {
    fail("epsilon removal: start state out of range");
  }
  std::vector<StdArc> arcs;
  const auto read_arcs = [&](int32_t state) {
    arcs.clear();
    for (fst::ArcIterator<StdVectorFst> iterator(*fst, state);
         !iterator.Done(); iterator.Next()) {
      arcs.push_back(iterator.Value());
    }
  };
  // Every arc is bounds-checked, fall back or not, before RmEpsilon reads
  // the FST.
  bool fall_back = false;
  for (int32_t state = 0; state < states; ++state) {
    read_arcs(state);
    for (const auto &arc : arcs) {
      if (arc.nextstate < 0 || arc.nextstate >= states) {
        fail("epsilon removal: an arc to a state the FST does not have");
      }
    }
    if (fall_back) continue;
    if (arcs.size() > kDuplicateScanArcs) {
      fall_back = true;
      continue;
    }
    for (size_t index = 0; index < arcs.size() && !fall_back; ++index) {
      const auto &arc = arcs[index];
      bool alike = arc.ilabel == 0 && arc.olabel == 0;
      for (size_t other = 0; other < index && !alike; ++other) {
        alike = arcs[other].ilabel == arc.ilabel &&
                arcs[other].olabel == arc.olabel &&
                arcs[other].nextstate == arc.nextstate;
      }
      fall_back = alike;
    }
  }
  if (fall_back) {
    fst::RmEpsilon(fst);
    check(*fst, "epsilon removal");
    return;
  }
  for (int32_t state = 0; state < states; ++state) {
    read_arcs(state);
    fst->SetFinal(state, fst->Final(state));
    fst->DeleteArcs(state);
    fst->ReserveArcs(state, arcs.size());
    for (auto arc = arcs.rbegin(); arc != arcs.rend(); ++arc) {
      fst->AddArc(state, *arc);
    }
  }
  fst->SetProperties(
      fst::RmEpsilonProperties(fst->Properties(fst::kFstProperties, false)),
      fst::kFstProperties);
  fst::Connect(fst);
  check(*fst, "epsilon removal");
}

// --- raw arcs -----------------------------------------------------------------

// `AddArc` with the labels as given: how a test puts a negative input label,
// which OpenFST stores and sorts but no label of the `openfst` crate is,
// into a grammar.
void add_raw_arc(StdVectorFst *fst, int32_t state, int32_t ilabel,
                 int32_t olabel, float weight, int32_t nextstate) {
  if (fst == nullptr) fail("raw arc: null FST");
  const auto states = fst->NumStates();
  if (state < 0 || state >= states) fail("raw arc: state out of range");
  if (nextstate < 0 || nextstate >= states) {
    fail("raw arc: target state out of range");
  }
  fst->AddArc(state, StdArc(ilabel, olabel, TropicalWeight(weight), nextstate));
}

}  // namespace night_heron_fst_ops
