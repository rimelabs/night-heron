# `night-heron-quark`

`night-heron-quark` defines the wire format exchanged between a Night Heron
text-normalization grammar and the runtime: the label stream a classifier emits
and a verbalizer consumes, the symbol table that names its structural tokens,
and the human-readable notation used in tests and diagnostics.

## Stream Format

A quark stream is a sequence of integer labels:

- `0` is epsilon.
- `1..=255` carry raw UTF-8 content bytes.
- Labels above `255` are structural tokens (`<Type>`, `</>`, `@field`, `~attr`,
  `<WORD>`, `<MARK>`, `<DIRECTIVE>`) resolved by name through a `SymbolTable`
  bundled with each FST archive.

Because content bytes and structural tokens never share a label, the wire
format requires no quoting or escaping. The reserved symbol `#quark=<major>`
carries the schema major version so the runtime refuses incompatible archives.

## Modules

| Module | Responsibility |
| --- | --- |
| `tree` | Syntactic `Stream`, `Token`, `Node`, `Member`, `Value`, and `ByteRange` |
| `symbols` | `SymbolTable`, symbol classification, and canonical label assignment |
| `parse` | `parse`, `parse_single`, and `parse_path` (with codepoint/byte spans) |
| `serialize` | `serialize` and `serialize_node` back to integer label sequences |
| `render` | `Display` and `FromStr` for the human-readable notation |
| `error` | Structured parse and serialization errors |

## Testing

```sh
cargo test -p night-heron-quark
```

## License

Licensed under the Apache License, Version 2.0 ([LICENSE](LICENSE)). See
[NOTICE](NOTICE) for third-party attributions.
