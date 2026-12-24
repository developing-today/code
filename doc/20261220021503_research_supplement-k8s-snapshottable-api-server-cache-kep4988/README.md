# Research Supplement: Kubernetes KEP-4988 -- Snapshottable API Server Cache

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b422` / Track F / `F559-F561`
- Primary Source: https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/4988-snapshottable-api-server-cache/README.md

## Overview

KEP-4988 (SIG API Machinery; Alpha in Kubernetes v1.33, Beta in v1.34 under
feature gate `ListFromCacheSnapshot`) enables `kube-apiserver` to serve
historical and paginated (continuation) `LIST` requests directly from the
in-memory B-tree watch cache instead of falling back to etcd. This reduces
memory allocation spikes and improves API Priority and Fairness (APF)
effectiveness on large clusters.

## Core Design Mechanisms

1. **Lazy B-Tree Snapshots**:
   - On each watch event, the cacher invokes `Clone()` on the B-tree store to
     capture a copy-on-write snapshot pointing to existing cached objects with
     minimal structural overhead.
   - Snapshots are indexed in a separate ordered tree keyed by
     `resourceVersion`, supporting efficient `nextSmaller` lookup when
     `resourceVersion` values are non-sequential.
   - If a requested `resourceVersion` is older than the earliest retained
     snapshot, `kube-apiserver` falls back to serving the `LIST` from etcd.
2. **Watch Cache Compaction Alignment**:
   - When the watch cache observes an etcd compaction revision, it truncates
     retained snapshot history up to that revision so compaction semantics
     remain Kubernetes-conformant.
3. **Automatic Cache Inconsistency Detection**:
   - Every 5 minutes per resource, the API server computes a hash over a
     non-consistent watch-cache `LIST` (`RV=0`) to get the latest cached `RV=X`
     and compares it against a consistent etcd `LIST` at `RV=X`.
   - On detected inconsistency, snapshots are reset and new snapshot collection
     is paused until the cache is confirmed consistent again.

## Spec-Gen Takeaways

- Model three explicit serving paths for exact-`RV` and continuation `LIST`
  requests: exact/nextSmaller snapshot hit, etcd fallback when `RV` precedes
  the compacted snapshot floor, and snapshot bypass during inconsistency
  recovery.
- Preserve compaction-horizon invariants so a watch cache never serves a
  `resourceVersion` that etcd has already compacted away.
