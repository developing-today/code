# Pure typed journal append descriptors (#21986)

## Intent and boundary

This slice adds `packages/id-journal`, without effects or compiler reflection.
`JournalHandle(entry)` binds a starting object ID, a latest-ID-or-genesis cursor,
and an explicit entry encoder. `append` produces a host-neutral request carrying
that identity, the expected predecessor, and caller-encoded bytes. It neither
writes storage nor advances the handle optimistically. Object IDs are opaque
strings pending the host wire contract; no syntactic or cryptographic validity
is inferred. An encoder is caller supplied: bytes are not certified as CBOR.

## Acceptance census against main

- Unchecked: pure id-journal package (no directory before this slice).
- Unchecked: pure id-graph `GraphQuery(row)` / `GraphDelta(row)` package.
- Unchecked: `id schema gen-roc` schema binding command.
- Unmeasured: capability revocation removes rows without leaking existence.
- Unmeasured: host journal forgery rejection with negative fixtures.

Only the first criterion is addressed here, limited to typed append descriptors.
Graph queries, subscriptions, host capability checks, signing/forgery verification,
code generation, and executing requests remain separate slices.

## Decision and verification

An explicit encoder makes the type parameter operational rather than phantom;
no upstream reflection or host dependency is needed. No authentication claims
are attached to constructing descriptors. The host must revalidate authority,
chain identity and expected predecessor before accepting the request.

Verified when `roc test packages/id-journal/tests/package.roc` passes using the
pinned compiler. The oracle is the immutable linked-list request model:
append preserves the starting ID and latest/genesis predecessor, applies the
bound encoder exactly, and leaves the handle unchanged. A finite exhaustive
property corpus crosses four cursors and all 256 U8 payloads. A separate record
entry demonstrates package-imported generic typing. Red scaffold deliberately
forgets the predecessor; the same assertions must fail before implementation.

References: [source proposal](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md),
[issue](https://github.com/developing-today/code/issues/21986).
