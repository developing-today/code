# Striped ID properties

S3.3 through S3.6, #27667. Exercise ten physical SQLite files plus one routing catalog in a temporary directory. The goals are exact content addressing across placements, stable global rankings, a verified move between shards and a recoverable publication boundary. Check the normal 10 million property profile separately from an explicitly guarded 100 million profile. No hosted service or live user data participates.

## Acceptance criteria

- Every property uses the same cabinet subject, value, canonical ID and sequence as compact-points. Resolve by the full digest with an indexed global directory. Placement follows the court, not the digest. Verify every sampled object before returning it.
- Compare leading, deep, partial and exhausted pages against a separate in-memory reference. Limit each shard to one lookahead beyond the page. Reject malformed or impossible snapshot cursors.
- Freeze writes, copy one court, verify every row and publish an immutable placement generation. Reopen the store at each boundary. Fail on tampering, missing material or an unexpected generation. Recovery must leave the previous generation readable. Old cursors retain their original placement and sequence high-water mark after both migration and a later append.
- Report physical file sizes, directory and active row counts, index plans, query percentiles, migration timing and peak process memory. Distinguish active objects from retained copies.

## Reproduction

Place the three modules beside compact-points.mjs in doc/super/bench. Use Node 24 and the repository graph dependencies. Run from the repository root on Fleet.

```sh
node --test doc/super/bench/striped-points.test.mjs
node doc/super/bench/measure-striped-points.mjs --smoke
node doc/super/bench/measure-striped-points.mjs > stripes.json
```

Smoke uses 32,768 properties. The default is 10 million with 500 samples per query group. A shorter stage accepts `--rows 1000000`. The 100 million experiment requires `--rows 100000000 --allow-100m` and a longer timeout. Provide a private local TMPDIR with at least 288 bytes per planned property plus 1 GiB free, roughly 3.96 or 29.88 GB respectively. The trial also checks free bytes during loading and before index sorts. Temporary files are removed after success or handled errors. Pick 1 to 8 hash workers and 100 to 10,000 samples with `--workers` and `--samples`.

Use `--source /absolute/path/to/points.sqlite` only with an operator-retained, trusted compact fixture. This opens it read-only, checks the original packed court subjects, and streams contiguous raw digest blocks from the file. It validates sequence, board and score for all imported rows. It trusts the original hash computation outside the sampled and migrated sets. Reports from an earlier trial cannot replace retained data. Without this option the installed ID codec generates every property again. Neither mode modifies the compact trial.

## Routing and bounds

The directory contains full raw 32-byte IDs, unique indexed to sequence. This fixture's sequence encodes the court slot. Each of 256 courts has one owner in each immutable generation. Initial placement uses the court number modulo ten. A lookup performs a directory seek, a placement seek and a rowid seek, then rehashes the reconstructed property. A stale or missing match is an error. Shards have a score-order index and a board index. The fixed fixture bounds make score times 100,000,001 plus sequence an exact unique integer tie-break key.

A cursor pins generation, inclusive sequence watermark and exclusive rank. Each shard returns at most limit plus one entries from courts it owned in that generation. Merge at most 510 candidates in memory, then verify each returned ID. Global cursors only advance when a further item exists. The independent oracle sorts rounds in memory and accounts for a truncated final round. The sample compares leading, deep, partial and exhausted pages. The benchmark times serial retrieval and validation. These are local SQLite observations with a warm page cache.

## Publication and recovery

Seed all but one property. Globally freeze mutations, persist a unique operation ticket, copy a court to a previously unused destination and verify its entire sequence, scores, directory bytes and content digests. Verify again inside the switch transaction after reopening. Publish a new ownership map and epoch together. Reject stale writers and stale tickets. Retain the old copy so previous generations stay readable. Commit the final property at its new owner and publish a fresh watermark. Report active directory entries separately from duplicate retained rows. The tests reopen after each phase, corrupt a verified copy, interrupt publication and append, and prove the source still serves the original cursor. Resume the recorded phase or explicitly abort an unpublished move. A previously retained destination cannot be recycled while an earlier generation can reference it.

The harness uses one SQLite coordinator with ten attached files on one host and FULL synchronous rollback journals. No distributed commit, crash or power-loss experiment is implied. File loss fails closed. An operator would need separate repair and backup procedures. The tests exercise SQL transaction rollback and clean process reopens. Directory growth, unbounded historical generations and global write freezing are intentional constraints of this prototype. At tenfold load, partition the directory by digest prefix while retaining court-based data ownership, introduce leased cursor generations with explicit expiry, freeze only affected courts, and verify a snapshot plus ordered change stream before switching a replicated placement catalog. A hosted system must test those operations with independent service failures, authorization, backpressure and latency budgets.
