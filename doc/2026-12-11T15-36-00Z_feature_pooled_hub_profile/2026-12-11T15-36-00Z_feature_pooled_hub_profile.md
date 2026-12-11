# Pooled hub profile — first slice (#22004)

Add an explicitly selected `RuntimeProfile::PooledHubV1`, leaving the existing engine as `LegacyV1` rather than claiming it implements the separate StrictV1 certification work. One process-wide pooled engine bounds concurrent resident core instances and memories to 128; memory is capped at 16 MiB per slot, with 32 MiB guards and CoW initialization. Compilation caches include profile identity both in memory and on disk. No existing caller is migrated.

Verified when: targeted sandbox tests demonstrate profile-separated module reuse and disk entries, a two-slot test engine rejects a third resident world and admits it after a drop, and recycled memory exposes zeros in a tail region untouched by guest initialization. Growth also stops at the lower of the store ceiling and pool ceiling. Oracles are engine/module identity, disk filenames, pool admission, untouched zero bytes and exact memory page counts.

## Criteria against origin/main

- Isolated pooled profile and cache identity: absent (`sandbox.rs` single engine and cfg3 salt).
- Bounded pooling / CoW / guards: absent (allocator feature disabled).
- Shared InstancePre: absent; deferred to next slice.
- Turn hibernation: snapshot/restore primitives exist; lifecycle scheduling absent.
- 10k worlds, RSS <4.5 GiB, VA <64 GiB, wake p99 <15ms: unmeasured; not claimed here.
- StrictV1 certification: separate dependency; current defaults are preserved.

References: [dual-engine ruling](../2026-12-03T00-15-00Z_design_id-phase2-aggregation/README.md#3-resolution-of-all-three-cross-track-technical-seams), [hosting research](../2026-12-02T19-30-00Z_research_track-h-scale-hosting-reflection/README.md).
