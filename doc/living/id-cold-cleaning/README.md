# Cold history: seal first, measure rewrites separately

Decision for [#27644](https://github.com/developing-today/code/issues/27644),
using the [Sprite LFS supplement](../../20261218090402_research_supplement-sprite-lfs-log-structured-fs-sosp91/README.md).
The `id-store` cold compactor sorts event descriptors, isolates tenants and
graphs, and seals a deterministic segment/manifest plan. It does not decide
whether already-published objects may be replaced or removed. Keep that
packing contract independent of any future cleaning strategy.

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
