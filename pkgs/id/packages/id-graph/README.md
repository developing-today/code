# Pure Roc graph descriptors

This package binds one result decoder to query descriptor bytes, and
represents additions, removals and a required reset as separate outcomes.
A reset tells the consumer to obtain a new authorized projection, not to
treat the feed as a complete empty result. Bytes and IDs here grant nothing.
Host query admission, subscription transport, revocation and schema codegen
are out of scope.

Run inline module `expect` checks (16 inline: 11 in [`Graph.roc`](Graph.roc), 5 in [`RunGraph.roc`](RunGraph.roc), and 0 in [`Backup.roc`](Backup.roc)) and external consumer tests (81 across the 4 modules in [`tests/package.roc`](tests/package.roc); 97 total) from the repository root with the repository-pinned Roc compiler on Fleet:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-graph/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-graph/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-graph/tests/package.roc
```

The [consumer suite](tests/package.roc) checks typed decoded rows, invalid row
inputs and the distinction between removal and reset. It runs
[`Consumer`](tests/Consumer.roc) (66 `expect` assertions),
[`BackupManifest0400z`](tests/BackupManifest0400z.roc) (3 `expect` assertions),
[`GraphBoundary1629z`](tests/GraphBoundary1629z.roc) (7 `expect` assertions), and
[`RunGraph0808z`](tests/RunGraph0808z.roc) (5 `expect` assertions). These tests
use local fixtures and send no requests to a live graph.

Build a typed query with `Graph.query(descriptor, decode_row)` and decode
frames with `Graph.decode_delta`, `Graph.decode_batch`, or
`Graph.decode_batch_with_limits`. `decode_batch` preserves the order of an
accepted list of frames. An invalid row returns an error without a partial
result. A reset anywhere in the list wins over all other frames and asks the
consumer for a new authorized projection. This helper does not accumulate
snapshots or manage a connection. For paged feeds, `Graph` also exposes
`decode_page`, `decode_pages`, `decode_pages_with_budget`,
`decode_pages_with_limits`, `decode_pages_with_page_limit`,
`remaining_payload_budget`, and `remaining_frame_budget`.

## Resume a bounded feed at a saved cursor

After validating pages supplied by the host for the same query, pass them
to `decode_to_expected_cursor(query, saved, expected, pages, limits)` when
you know the expected ending cursor independently. Each page's `prior` must
equal the previous cursor, and `through` describes the interval covered, not
a count of returned rows. For example, a filtered page without any changes
can still advance a saved cursor from 10 to 14:

```roc
Graph.decode_to_expected_cursor(query, 10, 14,
    [{ prior: 10, through: 14, frames: [] }],
    { pages: 1, frames: 0, payload_bytes: 0 })
# Ok(PageDeltas({ next: 14, deltas: [] }))
```

The SDK allows at most 16 pages and 256 frames per page. Set smaller caller
limits as needed. Count empty advancing pages against the page budget.
The payload budget counts raw added-row bytes and UTF-8 removal IDs, not
wire overhead or memory used by decoded rows.

If the expected end were 15, this example would return
`Err(UnexpectedFinalCursor)` with no partial cursor or deltas.
`Ok(PageResetRequired)` is different from a successful empty page: get a new
authorized projection rather than advancing the saved cursor. The helper
does not fetch pages, authenticate cursors or authorize access.

## Propose native graph changes

Roc programs on any platform can import `graph.Graph` by adding the path
to `packages/id-graph/package.roc` under `graph` in their package dependencies.
Use raw **descriptor** IDs from a host-approved view. File content hashes,
display names, signed record IDs and app-local keys do not identify those
descriptors. `Graph.is_descriptor_id` checks spelling only.

```roc
plan = Graph.plan([
    Link(child, "parent", parent, "", Bool.False),
    TextProperty(child, "category", "field note"),
    IntProperty(child, "confidence", 95),
    BoolProperty(child, "reviewed", Bool.True),
])
```

Use `Document(label, text)` to propose an inline UTF-8 document. The native host computes the hash and chooses local placement. Within a plan, `"$0"` refers to the first result, so the same batch can create, link and annotate documents. The host checks the 1 MiB per-document limit.

`Link` takes source, relation, target, note and a flag for a single
undirected fact. Any descriptor, including a link, can be the subject
of a property or either endpoint. Integer property values must fit the
portable safe-integer range. `Graph.plan` (along with `plan_with_budget`, `plan_with_limits`,
`raw_fields_fit`, and `encode_operation`) returns `Ok(json)` or an error
for more than 1,024 operations or more than 8 MiB of JSON. It emits a
proposal and performs no I/O. The native host checks the actual descriptor
IDs, value domains and references.

`Graph.workspace_proposal` builds an `id.workspace/v1` proposal JSON string
for an app workspace (`{ app_id, snapshot, persistence_hint, rev, pinned,
presets }`): it creates `Document("id.workspace/v1:<app_id>:active",
snapshot)`, attaches `schema`, `app_id`, `persistence_hint`, `rev`, and
`pinned` properties to `"$0"`, and links each preset via
`Document("id.workspace/v1:<app_id>:preset:<name>", command)` and
`Link("$0", "has_preset", label, name, Bool.False)`. Plans are bounded via
`plan_with_limits` to `{ operations: 64, bytes: 65536 }` and fall back to
`{"operations":[]}` if exceeded.

For a pure preview, supply the authorized descriptor map in the JSON
`objects` field alongside `operations` and pass the document to
`id graph eval` on stdin. For persistent changes, a trusted operator
can inspect the proposal and run
`id graph --store PATH apply < proposal.json` against a collection that
already contains the referenced descriptors. A sandboxed app cannot name
the store through this protocol. Never automatically apply proposals from
an untrusted app. The host must authorize writes separately.

See [Core Graph](../../apps/core-graph/README.md) for a pure projection
of public parent relationships.

## Run records and leaderboards (`RunGraph`)

`RunGraph` builds pure `id.run/v1` headers (`plan_run_header`), bounded frame batches (`plan_run_frames`), and `id.leaderboard/v1` claims (`plan_leaderboard_entry`). `plan_leaderboard_entry` enforces `is_leaderboard_excluded` (refusing `"pool"` and `"super-backroom-pool"` with `LeaderboardExcluded` while allowing `"pool-chemistry"`), rejects `next_tick_assisted` runs (`AssistedRun`), and validates provenance labels before constructing any graph plan.

## Exported functions and nominal types

- [`Graph`](Graph.roc) (exported via [`package.roc`](package.roc))
  - Types: `GraphQuery(row)`, `GraphFrame := [RowAdded(List(U8)), RowRemoved(Str), Reset]`, `GraphDelta(row) := [Added(row), Removed(Str), ResetRequired]`, `GraphBatch(row) := [BatchDeltas(List(GraphDelta(row))), BatchResetRequired]`, `GraphPage := { prior : U64, through : U64, frames : List(GraphFrame) }`, `Operation`.
  - Query and feed decoding: `query`, `decode_delta`, `decode_batch`, `decode_batch_with_limits`, `decode_page`, `decode_pages`, `decode_pages_with_budget`, `decode_pages_with_limits`, `decode_pages_with_page_limit`, `decode_to_expected_cursor`, `remaining_payload_budget`, `remaining_frame_budget`.
  - Feed inspection helpers: `batch_has_reset` (whether any frame is `Reset`), `frame_payload_bytes` (raw added bytes or UTF-8 removal ID; `Reset` costs `0`), `batch_payload_bytes` (total payload bytes across frames without decoding rows), `pages_frame_count` (total frame count across pages without decoding rows), `pages_payload_bytes` (sums `batch_payload_bytes` across pages without decoding rows), `pages_has_reset` (whether any page contains a `Reset` frame), `is_empty_page` (whether a page carries no frames).
  - Proposal planning and encoding: `is_descriptor_id`, `plan`, `plan_with_budget`, `plan_with_limits`, `raw_fields_fit`, `encode_operation`, `workspace_proposal`.
- [`RunGraph`](RunGraph.roc)
  - Types & constants: `RunHeader`, `RunFrame`, `LeaderboardClaim`, `max_run_frames`.
  - Eligibility & label helpers: `is_leaderboard_excluded`, `is_valid_provenance`, `check_leaderboard_eligibility` (`[Eligible, LeaderboardExcluded, AssistedRun, InvalidProvenance]`), `can_claim_leaderboard`, `run_doc_label`, `frame_doc_label`, `leaderboard_doc_label`.
  - Planning: `plan_run_header`, `plan_run_frames`, `plan_leaderboard_entry`.
- [`Backup`](Backup.roc)
  - `Entry`, `artifact`, `manifest_json`, `digest`.

## Backup

`Backup` writes the `id.backup/v2` node backup manifest for one app instance,
the format that [`crates/id-core/src/idbundle_v2.rs`](../../crates/id-core/src/idbundle_v2.rs) verifies.

- `Backup.artifact(name, media_type, text)` is an `instance_artifact` entry
  with the text's UTF-8 length and BLAKE3 hash.
- `Backup.manifest_json(app_id, backup_id, entries)` is the manifest JSON on
  `local-node`, created at 0, with no stores or worlds and the app as its one
  instance. Pass entries sorted by name.
- `Backup.digest(backup_id, instances, entries)` is its `manifest_digest`.

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [Graph, RunGraph, Backup] { lib: "../../examples/roc-world/package.roc", hash: "../id-hash/package.roc" }` with only pure Roc sibling package dependencies (`lib` and `hash`), zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1), or native stdio apps targeting [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Scheduled CI coverage

Scheduled validation for `id-graph` and the `pkgs/id` workspace is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts) alongside [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, covering Roc game apps and shared packages). Patch-series handoffs follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
