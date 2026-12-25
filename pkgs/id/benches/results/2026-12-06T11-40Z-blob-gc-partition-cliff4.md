# Blob GC safety under partition (#18847 cliff 4)

- attempted: 2026-12-06, one dispatch
- run (org-run, GitHub-hosted runner):
  [47640305181](https://github.com/developing-today/code/actions/runs/47640305181)
  (branch head `4177433869`, PR for this file)
- build: `cargo bench` profile (optimized), `--no-default-features`
- workload: `blob_gc_partition`. Three hosts (A, B and the backstop
  S), each running the real collector unmodified: its own
  `GenerationAuthority` with the fence and key non-reuse attested, its
  own `CollectionManifest`, and an in-memory object store that holds
  byte counts. 10,240 blobs of 512 KiB to 1.5 MiB (10.02 GiB). B is
  offline for ticks 250 to 750 of the run (500 ticks, half the
  connected run). Every host runs a collector pass every 50 ticks.
- fixture: stable blobs on every host; garbage blobs (10%) whose only
  reference is removed at tick 10; hand-off blobs (5%, 512) uploaded
  on A, mirrored to S and never fetched by B, where early in the
  partition B adds a new reference and A removes the old one; and
  partition uploads (10%) made on B while it is offline.
- replication: reference adds and removes reach connected hosts one
  tick later and cross the partition at reconnect. A host whose
  authority already fenced a blob refuses the late reference. After
  reconnect, anti-entropy rounds fetch every referenced blob a host
  lacks from any host still holding a retrievable copy (1 GiB per
  host per round) and resurrect a fenced blob (`begin_resurrection`,
  upload, `commit_resurrection`), then re-commit its references.
- oracle: graph views equal on every host after reconnect; `lost`
  counts referenced blobs with no copy left anywhere; inventories
  equal when every host serves a live copy of every surviving
  referenced blob. Stable-blob loss and unreclaimed garbage are
  errors.

Time is in ticks and byte transfer is modelled (sizes only), so the
safety curve is exact for this schedule and the convergence figures
are rounds and bytes, not wall time. The collector's CPU cost is
real.

## The curve

Grace is the collector's wait between fencing a blob and deleting it,
as a share of the 500-tick partition.

|        Grace | Hand-off blobs lost | Rescued | Late references refused | Resurrections | Repair rounds | Bytes moved at reconnect |
| -----------: | ------------------: | ------: | ----------------------: | ------------: | ------------: | -----------------------: |
|     10% (50) |          512 of 512 |       0 |                   1,024 |             0 |             1 |                 2.00 GiB |
|    25% (125) |                 512 |       0 |                   1,024 |             0 |             1 |                 2.00 GiB |
|    50% (250) |                 512 |       0 |                   1,024 |             0 |             1 |                 2.00 GiB |
|    75% (375) |                 285 |     227 |                   1,024 |           454 |             2 |                 2.39 GiB |
|    90% (450) |                   0 |     512 |                   1,024 |         1,024 |             2 |                 2.67 GiB |
|   100% (500) |                   0 |     512 |                   1,024 |         1,024 |             1 |                 2.50 GiB |
|   150% (750) |                   0 |     512 |                   1,024 |         1,024 |             1 |                 2.50 GiB |
| 200% (1,000) |                   0 |     512 |                   1,024 |         1,024 |             1 |                 2.50 GiB |

At every grace setting the graph views converged, no stable blob was
lost, every garbage blob was reclaimed on every host, and the
surviving inventories were equal after reconnect.

Collector cost at 10,240 candidates per pass: plan 12.8 to 14.1 ms
p50 and 15.9 to 19.2 ms p99 (about 1.4 µs per candidate), and 257 to
593 ms of stepping over the whole run.

The quick smoke (512 blobs, 200-tick partition) agrees: 23 of 26
hand-offs lost at 50% grace, none at 100%.

## What it shows

Per-host GC loses a blob whenever the grace runs out before the
partitioned reference arrives. A hand-off blob is fenced on A and S at
their first collector pass after its last reference there goes, and
deleted once the grace runs out. If that happens before B's reference
arrives, the bytes are gone everywhere, because B never fetched them.

Observed threshold for this schedule: the fences fell 50 to 150 ticks
into the 500-tick partition, so 350 to 450 ticks passed between a fence
and reconnect. Every hand-off was lost up to 50% grace, about half at
75%, and none from 90% (450 ticks). The run did not need the grace to
outlast the partition, only to outlast the time from each fence to
reconnect.

Sizing recommendation, which this run does not test at its boundary: a
fence can fall at any point in a partition, so the conservative rule
is a grace at least as long as the longest time a host can stay
offline while holding a reference others cannot see. For media the
grace is `GC_GRACE_MS`, 30 days, so a device offline for more than 30
days can come back to references whose only copies were collected.

The fence also makes a late reference fail even when the bytes
survive. Every hand-off reference from B was refused on both A and S
(1,024 refusals at every grace), because a fenced generation is no
longer referenceable. Nothing was lost at 90% grace and above only
because the reconnect repair resurrected each blob from a surviving
copy and re-committed the reference. The collector and authority are
not wired to real storage yet, and nothing outside the tests calls
`begin_resurrection`. So the wiring needs both a grace sized to the
longest expected partition and a resurrect-on-refused-reference path
in replication; either alone loses data or leaves the graph pointing
at unreferenceable content.

What this does not measure: real byte transfer and its wall-clock
convergence time, iroh-blobs as the store, more than one partitioned
host, partitions that split A from S, and restore of a whole world
export (Track I).

## Strict smoke for the documented model

Run from pkgs/id on the Fleet benchmark runner:

    ID_BENCH_GC_REQUIRE_ALL=1 cargo bench --locked --no-default-features --bench world_bench -- --only blob_gc_partition --quick

This runs the 100% grace point with the three simulated hosts and requires at
least one hand-off, no lost referenced content after healing, equal graph views,
equal surviving inventories, and reclamation of unreferenced content. The
ordinary benchmark still measures the full configured grace curve. Neither run
proves wall-clock transfers, safety for arbitrary partitions, or live storage
integration. Equal surviving inventories alone never establish no data loss.
