# Ceph CRUSH — Hierarchical Failure-Domain Placement Rules and Weighted Capacity Balancing

Issue: developing-today/code#25214 · Source: batch 21513-b126, Track A (A166–A168) follow-up; supplement `research-supplement-ceph-crush-sc2006-deterministic-placement-failure-domains-21513-b126-v1` · Refs #21513, #18437, #20785

## Purpose

Document the placement rules any decentralized object/shard placement
subsystem in this codebase must honour, using Ceph's CRUSH (Controlled
Replication Under Scalable Hashing, Weil et al. 2006) as the reference model:
deterministic, centrally uncoordinated placement that (a) spreads replicas
across a hierarchy of failure domains and (b) distributes data in proportion
to device capacity weights — without a lookup table that would itself become
a consistency and scaling problem.

## The hierarchy

Placement is computed over a tree of buckets. From the leaf up:

```
root (default)
└── rack            ← failure domain level 3 (power / ToR switch)
    └── host        ← failure domain level 2 (machine)
        └── osd / device   ← leaf: the only bucket that stores data
```

Rules:

1. **Buckets are containers, devices are leaves.** Only leaf devices hold
   data; every interior bucket exists purely to express a failure-domain or
   locality boundary (datacenter → room → rack → host in larger clusters).
2. **The hierarchy mirrors physical failure correlation.** Two devices that
   share a power feed, a top-of-rack switch, or a host must sit under the
   bucket that represents that shared fate — a hierarchy that lies about
   correlation produces placements that lie about safety.
3. **One device, one leaf position.** A device appears exactly once in the
   tree; multi-homing a device under two racks breaks the independence
   assumption the replica-separation rules below rely on.

## Replica placement rules (the CRUSH rule steps)

A rule is an ordered programme evaluated per placement group:

1. `take(root)` — start from a named root bucket.
2. `chooseleaf firstn N type <bucket-type>` — descend the tree, selecting
   **N distinct subtrees** at the chosen failure-domain level (e.g. `type
   host` for replica separation across hosts, `type rack` when rack-level
   separation is required), then pick one leaf under each.
3. `emit` — output the selected devices.

Invariants the rule must guarantee:

- **Separation:** no two replicas of the same object land in the same
  subtree at the rule's chosen failure-domain level. With replication size 3
  and `type host`, a single host loss costs at most one replica.
- **Sufficiency check:** the number of distinct subtrees at the chosen level
  must be ≥ the replication (or erasure-coding data+parity placement) count,
  or placement silently degrades — audit the cluster for this before raising
  a rule's separation level.
- **Determinism:** placement is a pure function of (object name, rule,
  hierarchy, weights). Any node can recompute it; there is no placement
  directory to replicate or repair.
- **Straw-bucket selection:** within a bucket, children are chosen by the
  straw2 pseudo-random proportional-selection algorithm — each child draws a
  value from a deterministic hash of (object, child) scaled by its weight,
  so selection probability tracks weight while remaining stable when
  unrelated children are added or removed.

## Weighted capacity balancing

- Each leaf carries a **weight proportional to its capacity** (convention:
  weight ≈ size in TiB). Interior bucket weight is the sum of its leaves.
- Expected data share of a device = its weight / total weight. A 8 TiB
  device should hold ~4× the data of a 2 TiB device; uniform-per-device
  placement in a mixed cluster is a bug, not fairness.
- **Reweight vs weight:** a temporary `reweight` (0.0–1.0) drains or thins a
  device without changing the hierarchy; setting reweight 0 is the standard
  pre-removal drain. Permanent capacity changes change the weight itself.
- **Minimal movement:** when a device is added, removed, or reweighted, only
  roughly the fraction of objects proportional to the weight delta should
  move (straw2's stability property). A placement change that remaps the
  whole cluster on a one-device change fails this requirement.
- **Balance monitoring:** track per-device utilisation variance against the
  weight-proportional expectation; sustained skew beyond a few percent
  indicates a hierarchy or weight error (usually a device placed under the
  wrong bucket, or a stale weight after a hardware swap), not bad luck.

## Failure behaviour

- **Device/host/rack loss:** surviving replicas keep the object available at
  reduced redundancy; recovery re-runs the same deterministic placement with
  the failed subtree excluded, so backfill targets are computable by every
  node independently.
- **Nearfull safeguards:** placement must respect device fullness ratios
  (backfillfull / nearfull / full) — CRUSH may select a device that policy
  then refuses; the audit trail must record refusals, since repeated
  refusals skew the effective distribution away from the weights.
- **Erasure coding:** the separation invariant applies to the full shard
  set (k+m distinct subtrees at the chosen level), not per shard class.

## Applying this beyond Ceph

Any subsystem here that places shards deterministically (rather than via a
coordinator) must document, per placement domain: its bucket hierarchy and
what physical failure each level represents, its separation level and
replica/shard count, its leaf weighting convention, and its measured
movement fraction on a single-device change. Absent one of those four, the
placement is unspecified and must not ship.

## References

- Weil, Brandt, Miller, Long, Maltzahn — *CRUSH: Controlled, Scalable,
  Decentralized Placement of Replicated Data* (SC 2006)
- Ceph documentation: CRUSH maps, rules, and device classes
- Supplement: `research-supplement-ceph-crush-sc2006-deterministic-placement-failure-domains-21513-b126-v1`
