# Atlas replica stage-1 harness

This one-shot tool measures an initial read-only pull of a real Atlas scan
shard with the pinned Turso Rust sync SDK (`turso` 0.8.4). It reports sync
network counters, elapsed time, local bytes, manifest rows, and chunk rows.
It never calls `push()`.

The tool accepts only `atlas-core-public-*` and `atlas-core-internal-*` scan
shards. It refuses secret tier before it reads the token file, creates the
local file, or opens the network. The token file must be a read-only Turso
token with mode 0600. A new local replica path must be absolute and not
exist; `--resume` is required to open an existing sync-owned file.

Example for the small internal scan shard:

```sh
install -d -m 700 "$HOME/.local/state/atlas-replica-stage1"
umask 077
fleet secrets get turso.atlas-core-internal-misc-01-token \
  > "$HOME/.local/state/atlas-replica-stage1/misc-01.token"
chmod 600 "$HOME/.local/state/atlas-replica-stage1/misc-01.token"
cd scripts/atlas-replica-stage1
cargo run -- \
  --tier internal \
  --database atlas-core-internal-misc-01 \
  --remote-url turso://atlas-core-internal-misc-01-dezren39.aws-us-east-1.turso.io \
  --token-file "$HOME/.local/state/atlas-replica-stage1/misc-01.token" \
  --local-path "$HOME/.local/state/atlas-replica-stage1/misc-01.db"
```

The local file is owned by the Turso sync SDK. Never inspect it with SQLite,
`tursodb`, or any other database opener while it is a synced replica.

## Scheduled verification & fleet registry

- **One-shot harness vs. scheduled CI:** This harness is operator-invoked on demand and does not run on a schedule. For scheduled verification of repo scripts and Atlas search, see [`.github/workflows/scripts-test.yml`](../../.github/workflows/scripts-test.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `5–15 min` per-job timeouts) and [`.github/workflows/atlas-search-pr.yml`](../../.github/workflows/atlas-search-pr.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `30 min` timeout).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md).
