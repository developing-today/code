# Cold history: seal first, measure rewrites separately

Decision for [#27644](https://github.com/developing-today/code/issues/27644),
using the [Sprite LFS supplement](../../20261218090402_research_supplement-sprite-lfs-log-structured-fs-sosp91/README.md).
The `id-store` cold compactor in
[`pkgs/id/crates/id-store/src/cold_compactor.rs`](../../../pkgs/id/crates/id-store/src/cold_compactor.rs)
(`plan`, `ColdEvent`, `CompactionConfig`, `CompactionPlan`, `SegmentPlan`,
`PlanConflict`, `SubjectBloom`) sorts event descriptors by
`(tenant, graph, predicate, subject, seq)`, isolates tenants and graphs into
segments sized within the 64–256 MiB band (`MIN_SEGMENT_BYTES` to
`MAX_SEGMENT_BYTES`, flagging single events larger than the maximum as
`SegmentPlan::oversize`), refuses conflicting same-key/different-hash forks as
`PlanConflict` entries while deduplicating byte-identical duplicates, attaches
a dynamic v2 `SubjectBloom` filter (`SBF2`, 1% target false-positive rate,
`16..=262_144` 64-bit words, `1..=16` hash probes, backward-compatible with
128-byte v1 filters), and seals a deterministic chained segment/manifest
digest plan. It does not decide whether already-published objects may be
replaced or removed. Keep that packing contract independent of any future
cleaning strategy.

Try age and utilization as **candidate ranking signals only**, not as
deletion authority. For example, a 100 MiB segment with 30 MiB still
required has at most 70 MiB of logical reclaim before accounting for
retention, pinned reads, request overhead and staging both versions. An
equally old segment with 90 MiB required has only 10 MiB of theoretical
reclaim and rewrites three times as much. If a published manifest still
needs the entire segment, actual reclaim is zero in either case.

## Evidence before adoption

Start under [#21512](https://github.com/developing-today/code/issues/21512)
with synthetic inventories, not hosted objects. Compare no rewriting,
fewest retained bytes first, and age/utilization ranking with identical
budgets. Report ratio of bytes rewritten to bytes actually reclaimable,
object count, range-read bytes and requests, and read-tail latency
separately. Add a pinned snapshot, a held history window, and a simulated
interruption between writing a replacement and publishing its manifest.
The old manifest must remain usable until new publication is complete;
retries must not discard a still-referenced object. A proven replacement
layout must retain the same authorized replay results and ordered signed
event identities, even if physical object names change.

This proposes a benchmark. It sets no age cutoff, changes no retention rule,
and makes no claim that any production history is eligible for removal.

## Automation & Schedule Registry

Scheduled workflows covering this area are indexed in the [Fleet Schedule Registry](../../fleet-schedule-registry.md):

- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *`, daily at 08:41 UTC and `workflow_dispatch`): Runs scheduled and manually dispatched `id` package verification and repository checks.
- [`nix-ci.yml`](../../../.github/workflows/nix-ci.yml) (`17 8 * * *`, daily at 08:17 UTC and `workflow_dispatch`): Runs scheduled and manually dispatched Nix flake builds and cross-package checks.
