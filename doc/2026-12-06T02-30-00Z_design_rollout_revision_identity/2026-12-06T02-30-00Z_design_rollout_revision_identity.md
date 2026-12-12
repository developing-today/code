# Immutable committed rollout revisions

Fix for [#20356](https://github.com/developing-today/code/issues/20356).

A revision number identifies one resolved configuration for the lifetime of a
`Rollout`. Track the highest committed revision independently of active and
previous slots. Stage accepts only revisions above that mark. Only commit
advances it; failed validation and aborted staging consume nothing. Rollback
continues swapping exact retained records and never lowers the mark.

Keep `RevisionNotAdvanced.active` as the actual active revision for source
compatibility and add `highest_committed` so errors explain the refusal after
rollback. Effect identity stays revision-based: preventing reuse makes it
unambiguous without changing effect records or compensation semantics.

Verified when the regression in `tests/config_rollout.rs` rejects identical and
changed reuse after rollback without state mutation, restores retained records,
isolates r3 effects, and retains the high-water mark after slot eviction.
Existing symmetric rollback and abort/retry tests remain part of the oracle.

The narrow remote venue copies the leaf `id-config` crate and the unchanged
integration test into a temporary standalone Cargo workspace; it avoids building
unrelated CLI/network dependencies. This is not a claim of full workspace CI.
