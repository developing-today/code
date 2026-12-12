# Atlas replica stage 1: internal scan shard measurement

**Checked:** 2026-12-02T22:01:31Z  
**Issue:** #11213, stage 1 of the staged plan in the [integration decision
record](../2026-11-23T04-10-00Z_decision_atlas_embedded_replica_integration/2026-11-23T04-10-00Z_decision_atlas_embedded_replica_integration.md)  
**Harness:** `scripts/atlas-replica-stage1`, PR #18548

## Target selection

The 2026-11-27 attempt named database `atlas` and received exactly
7,278,391,296 bytes before `error reading response body`. `atlas` is the
7.28 GB canonical monolith; that attempt did not establish whether the
chosen sync crate can bootstrap a scan shard.

Fresh Turso account inventory identified `atlas-core-internal-misc-01` as a
real internal scan shard. `turso db show` reported type `Turso`, size 5.3 MB,
and the live shard census records 841 chunks. The current Turso database list
contains no `atlas-core-public-*` scan shard, so the public live leg cannot be
run against an existing public shard in this account.

## Initial bootstrap

The PR's standalone harness used the pinned `turso` 0.8.4 sync SDK, a
read-only token resolved by the secret name
`turso.atlas-core-internal-misc-01-token`, and a new private local path. It
called the sync builder and read `chunks` plus `atlas_manifest` through the
sync SDK. It never called `push()` and did not open the replica file through
SQLite or `tursodb`.

Command contract:

```sh
cd scripts/atlas-replica-stage1
cargo run -- \
  --tier internal \
  --database atlas-core-internal-misc-01 \
  --remote-url turso://atlas-core-internal-misc-01-dezren39.aws-us-east-1.turso.io \
  --token-file "$HOME/.local/state/atlas-replica-stage1/misc-01.token" \
  --local-path "$HOME/.local/state/atlas-replica-stage1/<run>/misc-01.db"
```

Live command (the token value is read from its mode-0600 file and is not part
of the command line):

```sh
/tmp/atlas-replica-stage1-output/atlas-replica-stage1 \
  --tier internal \
  --database atlas-core-internal-misc-01 \
  --remote-url turso://atlas-core-internal-misc-01-dezren39.aws-us-east-1.turso.io \
  --token-file /home/user/.local/state/atlas-replica-stage1/misc-01.token \
  --local-path /home/user/.local/state/atlas-replica-stage1/misc-01-mamXep/misc-01.db
```

Observed output:

```json
{
  "bootstrap_network_received_bytes": 5547104,
  "bootstrap_network_sent_bytes": 72,
  "chunk_rows": 841,
  "database": "atlas-core-internal-misc-01",
  "elapsed_ms": 21910,
  "incremental_pull_changed": false,
  "incremental_pull_requested": false,
  "local_file_bytes": 5255168,
  "main_wal_size_bytes": 0,
  "manifest_rows": 10,
  "post_pull_network_received_bytes": 5547104,
  "post_pull_network_sent_bytes": 72,
  "tier": "internal"
}
```

The local replica file was mode 0600 under a mode-0700 directory. Initial
network receive was 5.55 MB (about 0.023% of the design's 24 GB monthly sync
allowance); the local file was 5.26 MB. This is one shard measurement, not a
measurement of the full 4–6 GB internal/public working set.

## Reopen and explicit pull

The same file was reopened with `--resume --pull`; output showed 841 chunk
rows and 10 manifest rows again, `incremental_pull_changed=false`, 85
additional bytes received, and 77 bytes sent. This verifies that the sync
SDK can reopen the persisted replica and issue an incremental pull. No
promotion occurred between the two reads, so visibility of a promoted row
after a pull remains unmeasured.

```json
{
  "bootstrap_network_received_bytes": 0,
  "bootstrap_network_sent_bytes": 0,
  "chunk_rows": 841,
  "database": "atlas-core-internal-misc-01",
  "elapsed_ms": 880,
  "incremental_pull_changed": false,
  "incremental_pull_requested": true,
  "local_file_bytes": 5255168,
  "main_wal_size_bytes": 0,
  "manifest_rows": 10,
  "post_pull_network_received_bytes": 85,
  "post_pull_network_sent_bytes": 77,
  "tier": "internal"
}
```

```sh
/tmp/atlas-replica-stage1-output/atlas-replica-stage1 \
  --tier internal \
  --database atlas-core-internal-misc-01 \
  --remote-url turso://atlas-core-internal-misc-01-dezren39.aws-us-east-1.turso.io \
  --token-file /home/user/.local/state/atlas-replica-stage1/misc-01.token \
  --local-path /home/user/.local/state/atlas-replica-stage1/misc-01-mamXep/misc-01.db \
  --resume --pull
```

## Verdict and remaining work

- **Initial-bootstrap leg:** passes for one real internal scan shard. The
  previously failing 7.28 GB monolith was not a scan-shard test.
- **Secret boundary:** the harness rejects secret tier before token-file or
  network access; this does not yet implement the production replica
  transport's tier gate.
- **Public shard:** not available in the live Turso inventory; no public data
  was created for this experiment.
- **Stage 1 remains incomplete:** promotion visibility and full working-set
  budget are still unmeasured. The explicit follow-up pull observed no new
  changes. Repeat `--pull` after a natural promotion and compare the shard's
  counters; measure the intended internal/public working set before
  asserting the design budget.
- **Next slice:** add the sync-owning process's `PipelineTransport` and
  production-path secret-tier refusal, then wire replica endpoints into
  discovery. Keep the synced file single-owner and open it only through the
  sync SDK ([Turso sync safety guidance](https://github.com/tursodatabase/agent-skills/blob/main/skills/turso-db/references/sync.md)).

Remote verification: focused tests and release build passed in Fleet run
46968786869; the artifact was published by run 46970783618. The first run
used the repository's nightly toolchain and failed in `branches 0.4.6`; the
standalone harness now pins the Atlas stable 1.99.1 toolchain.
