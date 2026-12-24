# Compact ID property index

S3.1 and S3.2 in #27667. The experiment asks whether one SQLite file can hold one, five and ten million distinct, reconstructable ID properties with full content IDs and indexed point and score queries. The acceptance budget is under 10,000,000,000 bytes at ten million properties. Measure each stage before extending the same file. Optional S3.3 evidence for a self-hosted file requires explicit opt-in at 100 million.

## Plan and correctness gates

1. Pack 256 cabinet file descriptors and their tiny text blobs with the installed ID graph codec. Store the full pack in the same SQLite file as the point rows. For every property compute its ID with the repository descriptor function. Store the unsliced 32 digest bytes. No generated row number is treated as a content ID.
2. Persist sequence, subject slot and integer result. The fixture defines an immutable property with a round key derived from sequence. Scores repeat by design to exercise ranking ties. The ordered rowid table has a unique digest index and a second index on board, score and descending sequence. Bulk-load in increasing sequence and let SQLite sort each index. Drop the trial indexes during expansion only in this disposable database.
3. At each checkpoint measure live pages for the subject data, point table and both indexes separately. Close and reopen the file read-only. Validate counts, minimum and maximum sequence, full ID width, SQLite quick_check and the expected query plans. Separate allocated file bytes from used pages and free space. Include schema pages in the total.
4. Test actual point hits, real but absent descriptor digests, leading top-25 and deep exclusive-cursor pages. An independent model sorts rounds without SQLite. Recompute every sampled ID from the canonical sorted JSON and compare with the stored BLOB. Round-trip sampled rows with their subjects through full graph packs. Fail on any inconsistent value, order, cursor, digest, file budget or missing index seek.
5. Report p50, p95, p99, peak, first call and throughput. Time point retrieval separately from full verification, and page retrieval separately from the oracle. Keep the post-reopen first sample visible. No cold OS cache, network, D1 quota enforcement, authorization, concurrency or online rebuild claim follows from this local experiment.

## Fleet reproduction

Run from doc/super/bench with Node 24, the dependencies installed in pkgs/id-explorer, a private local scratch filesystem and room for sorts and rollback journals.

```sh
node --test compact-points.test.mjs
node measure-compact-points.mjs --smoke
node measure-compact-points.mjs > compact.json
```

Smoke uses 32,768 rows and 100 samples. The default grows the same database to 1,000,000, 5,000,000 and 10,000,000 properties with 2,000 samples per query class per stage. To stop earlier set `--through 1000000` or `--through 5000000`. Choose 100 to 10,000 samples with `--samples` and one to eight hash workers with `--workers`. The default reserves one logical processor when possible and uses at most four workers. A single worker still uses a separate thread from the SQLite writer. JSON goes to stdout and progress to stderr. Temporary state is discarded on normal completion or a caught error. Record revision, runner allocation and mount type with the JSON.

Only on a dedicated host with a long timeout and at least 26.7 GB free, include the 100 million stage.

```sh
node measure-compact-points.mjs --through 100000000 --allow-100m > compact100.json
```

The preflight reserves 256 bytes per planned row plus 1 GiB on the scratch volume. This means about 3.64 GB free for the normal run. Recheck the 512 MiB floor every 32,768 insertions. Before the point index build require another 128 bytes per row above that floor. Before the score build require 64 bytes per row above it. These checks cannot reserve shared disk against concurrent users. Use a private TMPDIR. SQLite uses a 128 MiB writer cache and a fresh 64 MiB reader cache. Allow at least 1 GiB process room and additional memory for filesystem caching. Sort files, journal traffic and peak RAM are separate from final database bytes.

## Encoding and metrics

The file holds a full graph pack of 256 deterministic cabinet file descriptors and blobs. For each property, sequence is a positive rowid. Board is (sequence minus one) modulo 256. The subject is the ID of that board's file. The property key is round/ followed by the decimal sequence. The value is the recorded integer score. This workload uses a repeating arithmetic sequence of scores so ties have an independently checkable order. The ID is the actual 256-bit BLAKE3 digest of the canonical property descriptor. Reattach the codec's fixed public ID prefix and lowercase hex encoding when reading. All hash bits are stored. Reconstructing the object needs only its row, the stored cabinet pack and the v1 schema convention.

Worker threads hash contiguous blocks with the installed codec, retaining at most one pending 1 MiB digest block per worker plus the current block. One writer consumes blocks in order and binds groups of up to 128 rows per statement inside a transaction. The reported insert time overlaps hashing. Each ingestion interval counts only newly added rows. The two index build times cover all rows at that stage. Total phase time includes index removal, ingestion, rebuilds, reopen, integrity checks and oracle work.

Page-size times the change in live pages attributes bytes to each index as it is created. One schema page and the cabinet table are accounted separately. The point table includes its rowid B-tree. The sum of table, indexes, schema, cabinets and free pages must equal the physical file size. The budget compares the physical file with ten billion decimal bytes, including any free pages. The ID unique index enforces global uniqueness for the fixture. The score index supports board-local top pages and stable pagination with a two-column exclusive cursor. Sequence breaks ties.

The miss keys are genuine property digests with sequences beyond the current watermark. They can become hits at a later stage. A hit reads by all 32 bytes. The verified-hit clock includes reconstructing and hashing the returned property. The top and deep clocks cover up to 26 full result rows including the extra row for cursor detection. A separate reference sort checks every row and the next cursor, including truncated and exhausted ranges. A full export of sampled objects reuses the stored cabinet pack and the codec's own verification. Peak RSS is cumulative for the process.

## Scope and next steps

This is a compact, homogeneous property projection. It does not carry arbitrary descriptor bodies, heterogeneous relations, accounts, full text or private histories. The full public-feed schema has its own native-feed and durable-ingress trials. At tenfold volume try the guarded self-hosted file and compare ten independently rebuilt, board-scoped shards. A directory for digest-only requests must still store entire IDs and routing generations. Pin each top-page merge to a common publication watermark and migrate one board by snapshot, catch-up and verified generation change. That design requires its own routing and failure evidence. A local passing file alone cannot establish a provider quota, a deployed database capacity or migration safety.
