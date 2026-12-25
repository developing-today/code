# Research Supplement: Amazon Ion -- Binary Symbol Tables, IVMs & Stream Scoping

- **Batch**: `21513-b163` (`code-producer-seat`)
- **Track / Cells**: Track C (`C214`-`C216`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Amazon Ion Symbols Specification](https://amazon-ion.github.io/ion-docs/docs/symbols.html), [Developers' Guide to Ion Symbols](https://amazon-ion.github.io/ion-docs/guides/symbols-guide.html), and [Ion Binary Encoding](https://amazon-ion.github.io/ion-docs/docs/binary.html), detailing how Amazon Ion achieves compact binary serialization via integer symbol IDs, Ion Version Markers (IVMs), and top-level local/shared symbol tables.

## 2. Ion Version Markers (IVMs) & Stream Initialization (`C214`)

- **Binary vs. text IVM**: In Ion binary, an initial Ion Version Marker is **required** and encoded as the four-byte sequence `E0 01 00 EA` (Ion 1.0). In Ion text, `$ion_1_0` is optional (implicitly assumed at stream start) and must appear unquoted and unannotated at the top level (`ann::$ion_1_0` is a regular annotated symbol, not an IVM).
- **Stream reset semantics**: An IVM can also appear at non-initial top-level positions in a stream; every top-level IVM switches the parser to the indicated Ion version and resets the current symbol table back to that version's **system symbol table** (`"$ion"`).

## 3. System, Shared, and Local Symbol Tables (`C215`)

- **Integer symbol IDs in binary**: Every Ion binary symbol is stored as an integer symbol ID whose text mapping is resolved against the active symbol table at the point where the top-level value starts.
- **Three table tiers**:
  - _System symbol table_ (`"$ion"`): Built-in reserved symbols for Ion itself (such as `$ion_symbol_table` and `$ion_shared_symbol_table`); imports named `"$ion"` are ignored.
  - _Shared symbol table_: Out-of-band versioned symbol catalog imported by name, version, and optional `max_id` so repeated field names do not need to be transmitted in every document.
  - _Local symbol table_ (`$ion_symbol_table::{ imports:[...], symbols:[...] }`): Appears only at top level and becomes the active table for subsequent top-level values until replaced or reset by an IVM.

## 4. Reader Bounds & Writer Allocation Rules (`C216`)

- **Out-of-range symbol IDs**: If a binary reader encounters a local symbol ID greater than the current local symbol table's `max_id` or less than zero, it MUST raise an error. If a symbol ID falls in an unknown shared-import range (below `min_local_id`), raw text APIs raise an error while `SymbolToken` APIs preserve the `importLocation` with undefined text.
- **Writer deduplication**: Binary writers emit the lowest existing local symbol ID for already-known text, and append unseen symbol text to the local symbol table (incrementing `max_id`), always serializing the local symbol table unless no user `SymbolToken`s occurred since the last IVM.

## 5. Actionable Engineering Takeaways

1. **Avoid `$`-prefixed application symbols**: Names starting with `$` (especially `$ion` / `$ion_*`) are reserved by Ion conventions for system tools and spec extensions.
2. **Use shared symbol tables for high-volume homogeneous streams**: Pinning `imports` with explicit `version` and `max_id` eliminates per-payload key-name overhead while preserving forward evolution.
3. **Emit top-level IVMs at concatenated-stream boundaries**: Resetting the symbol table at framing boundaries prevents local table growth across long-lived binary streams.

## 6. References

- [Amazon Ion Symbols Specification](https://amazon-ion.github.io/ion-docs/docs/symbols.html)
- [Developers' Guide to Ion Symbols](https://amazon-ion.github.io/ion-docs/guides/symbols-guide.html)
- [Ion Binary Encoding](https://amazon-ion.github.io/ion-docs/docs/binary.html)
  - _System symbol table_ (`"$ion"`): Built-in reserved symbols for Ion itself (such as `$ion_symbol_table` and `$ion_shared_symbol_table`); imports named `"$ion"` are ignored.
  - _Shared symbol table_: Out-of-band versioned symbol catalog imported by name, version, and optional `max_id` so repeated field names do not need to be transmitted in every document.
  - _Local symbol table_ (`$ion_symbol_table::{ imports:[...], symbols:[...] }`): Appears only at top level and becomes the active table for subsequent top-level values until replaced or reset by an IVM.
