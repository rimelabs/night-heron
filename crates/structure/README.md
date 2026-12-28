# `night-heron-structure`

`night-heron-structure` provides the typed linguistic AST, ambiguity envelope,
structural signatures, distance metrics, and Datalog structural constraint
checker (`ascent`) for Night Heron text normalization.

## Overview

- **`node` & `vocabulary`:** Typed `Core` structures (`Quantity`,
  `TemporalName`, `Identifier`, `SequencePosition`, `IndexVector`, `Interval`,
  `DistributivePair`, `Text`, constructions, and `Sequence`), `Attachments`,
  and realization `Hint`s.
- **`marshal`:** Bidirectional conversion (`from_quark` / `to_quark`) between
  `night-heron-quark` wire nodes and typed `Node` values, including shared
  unit/magnitude distribution and factoring.
- **`constraints`:** Locale-aware Datalog rules (`check_in` / `check_all_in`)
  verifying structural invariants using embedded schema, CLDR `48.2.3`,
  `libphonenumber` `9.0.40`, and English unit metadata (`data/*.json`).
- **`signature` & `distance`:** Pure-function candidate signatures and
  `distance_in_kind` / `assertion_delta` comparisons.
- **`envelope` & `catalogue`:** `SentenceAnalysis`, `AnalyzedSpan`,
  `Candidate`, `Decision`, `Outcome`, and `tables.tsv` catalogue parsing.

## Testing

```sh
cargo test -p night-heron-structure
```

## License

Licensed under the Apache License, Version 2.0 ([LICENSE](LICENSE)). This crate
embeds locale and unit metadata derived from Unicode CLDR `48.2.3`
(`Unicode-3.0`) and Google `libphonenumber` `9.0.40` (`Apache-2.0`); see
[NOTICE](NOTICE) for full third-party notices.
