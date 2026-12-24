# World blob authorization resolver

Task 26008, lane code-h; relates to #5528 and [design #3397](../2026-11-01_design_id3397.md).

## Intent and boundary

Add a read-only Rust resolver, without enabling a transport or touching hosted storage. Require a verified caller in the hub's configured jurisdiction before name lookup or an existing-world opener. Validate the supplied world capability through the live world actor, and return the world's immutable identity/jurisdiction and participant id. Hosted account binding ids are not world identities or participant ids.

The resolver must never create a world. Missing/foreign callers, unknown worlds and invalid/revoked/wrong-world capabilities fail closed. Guest admission remains disabled. The result is a point-in-time admission fact, not a durable capability or authorization to read arbitrary hashes: future consumers must still check world-owned references, partition-local storage, and revocation on each operation.

## Verified when

Focused `id-worlds` unit tests prove zero opener calls for missing/foreign caller jurisdiction, unknown-world refusal without creation, immutable identity distinct from binding identity, and live actor refusal after revocation or for another world's capability. Property tests exercise the pre-lookup jurisdiction invariant. Tests name their oracles. Builds/tests are dispatched remotely; queued evidence is not a passing result.

## Parent acceptance state

- Existing jurisdiction-aware hub admission and signed caller-context verification are foundations, not a world-blob resolver.
- This slice supplies only the resolver and its negative tests.
- Blob ownership/reference completeness, bucket routing, GC, migration and production integration remain unchecked here. No residency guarantee is made.
