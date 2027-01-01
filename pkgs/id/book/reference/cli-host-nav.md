# Host mode and graph navigation: `id host` and `id nav`

Source: `pkgs/id/crates/id-cli/src/cli/host.rs`, `pkgs/id/crates/id-cli/src/cli/nav.rs`, and the `Host`/`Nav`/`NavExport` variants in `pkgs/id/crates/id-cli/src/cli/mod.rs` under https://github.com/developing-today/code/blob/main/pkgs/id/ — provenance only; this chapter is complete without following it.

Two top-level families sit outside the file/world/group families: `host`, which operates a data root of world directories, and `nav`, which walks a typed graph: a snapshot file, or the note graph of this node's event store. The global flags from [The id command line](cli.md) apply as usual.

## `id host` — host mode over a data root

Host mode (#10693) runs and operates a **data root**: a directory holding one subdirectory per world (each with `journal.jsonl` and `modules/`, the same layout a laptop host uses) plus the host file `host.json`, which records each world's lifecycle state — **live**, **asleep**, or **archived** — and its recorded transitions. Exports are signed with `host.key` in the data root, created on first run.

The 28 `id host` verbs (`HostCommand` in [`crates/id-cli/src/cli/host.rs`](../../crates/id-cli/src/cli/host.rs)) fall into eight groups:

- **Host loop** — `run` starts host mode over a data root, replays live worlds, and serves operator commands on `host.sock` until Ctrl-C.
- **Read-only** — `list`, `propose-archive`, `inspect`, and `key` open no world and write nothing (except `key`, which creates `host.key` when missing).
- **Host-file editors** — `pin`, `wake-mode`, `disk-limit`, `jurisdiction`, `region`, and `snapshots` act on the running host when one answers on `host.sock` in the data root; otherwise they edit the host file directly, which `id serve --world-host` and the next `id host run` pick up.
- **Adoption and import** — `adopt` records a world directory copied into the data root as an asleep world, and `import` verifies and unpacks a signed world export bundle into the data root; both reach the running host when one answers, or update the host file directly.
- **Running-host verbs** — `start`, `stop`, `archive`, `restore`, `export`, `migrate-out`, and `abort-migration` reach the running host over `host.sock`, a socket only the operator who runs the host can use.
- **Offline verbs** — `drill`, `drill-all`, `drill-status`, and `delete-world` work on the data root directly, without the running host (`drill` and `delete-world` act on asleep or archived worlds and require no host to hold the target world live).
- **Atomic migration and read-only replica verbs** — `migrate` (`run`, `prepare`, `apply`, `commit`, `rollback`) runs 3-phase atomic world migrations between data roots or across hosts (#20627), and `replica` (`place`, `status`, `list`, `remove`) manages hosted read-only world replicas under `<root>/.replicas` (#20628).
- **LAN and multi-instance pool verbs** — `lan` (`start`, `discover`, `ticket`, `status`) hosts and inspects LAN games with signed Shape 2 tickets, and `pool` (`status`, `spawn`, `route`, `scale`, `peers`, `drain`) operates a multi-instance game/utility pool.

Every verb takes the data root as its first positional argument. The transition verbs take `--actor` (default `operator`), recorded on the transition they make, and most take `--json` to print the host's answer as JSON instead of a line.

### `id host run`

```
id host run <ROOT> [--start <WORLD>]... [--actor <ACTOR>]
```

Run host mode over a data root until Ctrl-C. Startup replays every world the host file records live, then starts each `--start` world. While it runs, the operator verbs above reach it over `host.sock`. Ctrl-C drains every live world and leaves the host file as it stands, so the next run replays the same worlds back to live. A data root without a host file gets one rebuilt from its directories, with every world asleep.

### `id host list`

```
id host list <ROOT> [--json]
```

List every world under a data root with its lifecycle state, storage bytes, and last state change — without opening any world and without writing the host file. This is the read-only census of a root; `id serve --world-host` refers operators to it for world states.

### `id host propose-archive`

```
id host propose-archive <ROOT> <ASLEEP_BYTES> [--json]
```

Propose which asleep worlds to archive to bring asleep storage within the byte budget `<ASLEEP_BYTES>`, least recently changed first, never proposing a pinned world. Proposes only: nothing is archived until you run `id host archive`.

### `id host start` / `stop` / `archive` / `restore`

```
id host start   <ROOT> <WORLD> [--actor <ACTOR>] [--json]
id host stop    <ROOT> <WORLD> [--actor <ACTOR>] [--json]
id host archive <ROOT> <WORLD> [--actor <ACTOR>] [--json]
id host restore <ROOT> <WORLD> [--actor <ACTOR>] [--json]
```

The four lifecycle transitions, all on the running host:

- `start` — asleep → live, by replay. An archived world is refused until it is restored.
- `stop` — live → asleep: the world is drained, then recorded asleep.
- `archive` — asleep → archived: the world no longer wakes on its own, and an operator must restore it first.
- `restore` — archived → asleep.

### `id host adopt`

```
id host adopt <ROOT> <WORLD> [--actor <ACTOR>] [--json]
```

Adopt a world directory copied into the data root while the world was asleep (#10697): the host file records it as an asleep world, so it appears in `host list` and can be started. `<WORLD>` is the directory's name under the root; the directory must hold a `journal.jsonl`. A world the host already records, a missing directory, and a directory without a journal are all refused, and nothing is recorded then. This is the copy-in step of the deployment pack: stop the world at its source, copy its directory in, adopt it here.

### `id host pin`

```
id host pin <ROOT> <WORLD> [--off] [--json]
```

Pin a world always-live, or unpin it with `--off`. A serving process never closes a pinned world for idleness or to make room for another; this is also the mechanism `id serve --world-host` points to instead of an idle timeout of `0`.

### `id host wake-mode`

```
id host wake-mode <ROOT> <WORLD> <connect|operator> [--json]
```

Set how an asleep world wakes: `connect` (a client's connection wakes it — the default) or `operator` (only `id host start` wakes it).

### `id host disk-limit`

```
id host disk-limit <ROOT> <WORLD> <LIMIT|off> [--json]
```

Set the maximum bytes a world's directory may hold for it to wake, or lift the limit with `off` (#13748). Over its limit a world wakes neither for a client nor for `id host start`; a live world is not paused, only refused at its next wake. Acts on the running host when one answers on `host.sock`; otherwise edits the host file directly.

### `id host jurisdiction`

```
id host jurisdiction <ROOT> <WORLD> <JURISDICTION> [--json]
```

Bind a world to a jurisdiction (#3898), such as `eu` (lowercase ASCII letters, digits, or hyphens). The binding is permanent: repeating the same label changes nothing, and another label is refused. Reaches the host file as `pin` does.

### `id host region`

```
id host region <ROOT> <WORLD> <REGION> <SHARD> [--json]
```

Bind a region of a coordinator world `<WORLD>` to a shard world `<SHARD>` (#3898). The shard must be another world with the same jurisdiction. The binding is permanent: repeating the same binding changes nothing, and another shard for the same region is refused. Reaches the host file as `pin` does.

### `id host key`

```
id host key <ROOT>
```

Print the host's export signing key (64 hex digits), creating `host.key` in the data root — readable by its owner alone — when it is missing. Give this key to whoever restores this host's exports: `id host import` pins it with `--source`.

### `id host export` / `import`

```
id host export <ROOT> <WORLD> <FILE> [--json]
id host import <ROOT> <FILE> --source <KEY> [--actor <ACTOR>] [--json]
```

- `export` — export a live world on the running host to a new file: its journal, directory facts, and active module as signed replication frames. The world keeps serving, and the file must not already exist. Start an asleep world first.
- `import` — restore an export file as a new asleep world in a data root, verifying every frame against the signing key pinned with `--source` (the exporting host's `id host key` output). Goes through the running host when one answers; otherwise writes the world directory and the host file itself. A tampered, cut, or wrongly signed file restores nothing.

### `id host migrate-out` / `abort-migration`

```
id host migrate-out <ROOT> <WORLD> <FILE> [--actor <ACTOR>] [--json]
id host abort-migration <ROOT> <WORLD> [--actor <ACTOR>] [--json]
```

- `migrate-out` — hand a world on the running host (`id host run`) to another host (#20627). The host stops the world if it is live, records it archived so nothing wakes or writes it, exports it signed to `<FILE>` (which must not exist), and records the handoff head in the world's host-file record. It prints `migrated-out <world> entries=<n> source=<key> <file>` and the `id host import` line to run on the target. While the record stands, `restore` refuses the world. Running it again writes a fresh export of the same head to a new file, so a failed transfer is redone. A node run by `id serve --world-host` refuses this verb for now.
- `abort-migration` — take back a migration on the running host: clear the handoff record and restore the world asleep, so this host serves it again. Only correct when the target host never imported the world: two hosts serving one world would fork it.

### `id host drill`

```
id host drill <ROOT> <WORLD> [--json]
```

Run a one-shot restore drill for a hosted world (#13744): replay the world, export its latest signed snapshot, restore the export into a fresh scratch world outside the data root, replay the scratch to the same journal head, and compare. The source world is never mutated and the scratch is never adopted; the attempt is appended to `.drills.jsonl` in the data root, and a failed drill exits non-zero after recording it. The drill opens the world itself rather than asking a running host, so drill an asleep or archived world: a live world's journal is locked by its host and the drill fails at its `open-source` stage. Scheduling is a follow-up, not part of this verb; `drill-status` is the missing-success alarm.

### `id host drill-all`

```
id host drill-all <ROOT> [--json]
```

The host-wide restore-drill entrypoint for a timer (#13744): run a restore drill for every world the host file records in `<ROOT>`, in name order. Each attempt is appended to `.drills.jsonl` exactly as `drill` records it, and one line per world is printed in the `drill` format (or, with `--json`, the records as one JSON array). A world's failure never stops the later worlds; the command exits non-zero at the end naming every world whose drill failed, so a host timer can invoke this single command and alert on its exit code. Installing the timer and choosing its cadence are a separate slice; pair it with `drill-status` as the missing-success alarm.

### `id host drill-status`

```
id host drill-status <ROOT> [<WORLD>] [--max-age <DURATION>] [--json]
```

The missing-success alarm for restore drills (#13744). Reads `.drills.jsonl` and prints one line per world, `drill-status <world> <fresh|stale|deleted> last-pass=<age|never> last-attempt=<age|never> [pass|fail]`, for one world or every world the host file records (archived ones included) plus every world a deletion tombstone names. A world is fresh when its newest _passing_ drill is no older than `--max-age` (default `7d`); a newer failed attempt is shown but does not hide an older pass inside the window. The command exits non-zero, naming the stale worlds, when any checked world has no passing drill in the window, so a timer or monitor can run it as-is. A deleted world reads `deleted` and never fails the alarm. It only reads and never runs a drill.

### `id host delete-world`

```
id host delete-world <ROOT> <WORLD> [--json]
```

Delete a world everywhere the host holds it (#18856, world-archive contract §3): the one operation allowed to reach further than pruning. It first exports the live journal, signed by the host key, and appends the deletion tombstone (the world's identity, journal head and journal digest from that export's manifest) to `.drills.jsonl` — a deletion that cannot record its tombstone does not proceed. It then removes every snapshot set under the host's snapshot root, the world's live directory, and the host file's record of it, and prints `deleted <world> head=<n> sets-removed=<k> live-removed=<bool>` (or the report as JSON). Like the drills, it opens the data root itself rather than asking a running host: stop the host first.

### `id host snapshots`

```
id host snapshots <ROOT> [--world <WORLD>] [--every <DURATION> --keep <N> [--max-age <DURATION>] | --off | --inherit] [--json]
```

Show or set scheduled snapshots (#13739): how often a running host takes a signed export of each live world, and how many sets it keeps. With no `--world` this addresses the host-wide default; with one, that world's own policy and its sets on disk. `--every` (a duration such as `90m`, `6h`, or `1d`, at least 60s) and `--keep` (newest sets kept) set a policy together; `--max-age` additionally prunes older sets, and the newest set is always kept. `--off` turns scheduled snapshots off (sets already taken stay); `--inherit` drops a world's own policy so it follows the host default. With none of the setting flags, the verb only shows.

### `id host inspect`

```
id host inspect <ROOT> <WORLD> [--json]
```

Show one world's record without opening it: lifecycle state and every recorded transition, journal entries, version and torn tail, module count, storage bytes, and what the last restart replay found. Writes nothing.

### `id host migrate`

Migrate a hosted world atomically between data roots or across hosts (#20627): quiesce/drain the source and write a signed export archive, verify and atomically import on the target, then archive the source on commit or roll back on failure.

```
id host migrate run <FROM_ROOT> <WORLD> <TO_ROOT> [--bundle <FILE>] [--keep-bundle] [--start-target] [--resume] [--actor <ACTOR>] [--json]
id host migrate prepare <ROOT> <WORLD> <FILE> [--receipt <FILE>] [--actor <ACTOR>] [--json]
id host migrate apply <ROOT> <FILE> --receipt <FILE> [--start] [--resume] [--actor <ACTOR>] [--json]
id host migrate commit <ROOT> <WORLD> --receipt <FILE> [--actor <ACTOR>] [--json]
id host migrate rollback <ROOT> <WORLD> --receipt <FILE> [--actor <ACTOR>] [--json]
```

- `run` — execute the complete 3-phase atomic migration between two local data roots (`<FROM_ROOT>` to `<TO_ROOT>`): prepare (quiesce/drain + signed export), apply on target (verify + atomic import + optional `--start-target`), and commit (archive source) or automatic rollback on failure. `--bundle` overrides the export archive path (defaults to `<from_root>/.migrations/<world>-<id>.idexport`); `--keep-bundle` retains the archive after commit; `--resume` idempotently resumes an interrupted migration recorded in `<from_root>/.migrations/<world>.json`; `--actor` defaults to `operator`.
- `prepare` — Phase 1 (source host): quiesce/drain `<WORLD>`, write its pinned signed export archive to `<FILE>` (which must not exist), and save the JSON handoff receipt (`--receipt`, defaults to `<file>.receipt.json`). `--actor` defaults to `operator`.
- `apply` — Phase 2 (target host): verify `<FILE>` against `--receipt`, enforce `collision=REJECT` and tombstone refusal, atomically import and adopt as an unpinned world, and optionally `--start` it on the running target host. `--resume` succeeds idempotently if that exact migration ID already landed on `<ROOT>`; `--actor` defaults to `operator`.
- `commit` — Phase 3a (source host): after verified target apply, archive the drained source world using `--receipt` so it cannot restart into split-brain. `--actor` defaults to `operator`.
- `rollback` — Phase 3b (source host): after target failure, restore the source world's prior wake mode using `--receipt` and restart it live if it was live before Phase 1 (refused once committed/archived). `--actor` defaults to `operator`.

### `id host replica`

Manage hosted read-only world replicas under `<root>/.replicas` (#20628). Replicas are structurally read-only (`is_replica: true`, `promotion_policy: "never_promote"`) and never promoted in place.

```
id host replica place <ROOT> <FILE> --source <HEX> [--name <NAME>] [--refresh] [--json]
id host replica status <ROOT> <NAME> [--writer-root <DIR> | --writer-entries <N> [--writer-sequence <N>]] [--json]
id host replica list <ROOT> [--json]
id host replica remove <ROOT> <NAME> [--json]
```

- `place` — place or atomically refresh (`--refresh`, preserving prior valid state on error) a hosted read-only replica from a signed `id-world-export/1` archive `<FILE>`, verifying against the 64-hex Ed25519 key `--source` (alias `--source-key`). `--name` sets the local placement name (defaults to the export's verified world ID). Refuses collisions with writable, tombstoned, or migrating worlds in the same data root.
- `status` — inspect a placement's verified `ReplicaCursor`, `is_replica: true`, `promotion_policy: "never_promote"`, and optional lag against a writer head via `--writer-root <DIR>` (local writer root) or `--writer-entries <N>` (optionally paired with `--writer-sequence <N>`, both conflicting with `--writer-root`).
- `list` — list every hosted read-only replica placed in `<ROOT>`.
- `remove` — remove the named hosted read-only replica placement from `<ROOT>`.

### `id host lan`

Host, discover, and inspect LAN games with signed Shape 2 tickets and validated encrypted custom relays (#23029):

```
id host lan start <ROOT> <APP_ID> [--world-id <ID>] [--title <TITLE>]
                  [--max-players <N>] [--relay-url <URL>]... [--lan-addr <ADDR>]...
                  [--shape <SHAPE>] [--persistence <CLASS>] [--ttl-secs <SECS>] [--json]
id host lan discover <ROOT> [--app-id <APP_ID>] [--json]
id host lan ticket <ROOT> <INSTANCE_ID> [--verify] [--json]
id host lan status <ROOT> [--json]
```

- `start` — start hosting a packaged game or utility app (`<APP_ID>`) on LAN and mint a signed Shape 2 ticket. Defaults: `--max-players 4`, `--shape solo-lan` (values: `solo-lan`, `friend-ticket`, `community-hub`, `hosted-backstop`), `--persistence autosaved` (values: `ephemeral`, `autosaved`, `pinned`), `--ttl-secs 300`. `--relay-url` accepts `https://` or loopback `http://` encrypted relays (repeatable); `--lan-addr` supplies direct LAN socket hints (repeatable).
- `discover` — list verified LAN game advertisements discovered in the host's directory, optionally filtered by `--app-id`.
- `ticket` — print the signed `id-ticket://v2/...` URI for `<INSTANCE_ID>`; pass `--verify` to verify its signature, relay URLs, and TTL against the current time.
- `status` — show LAN host controller status, hosted instances, and path telemetry.

### `id host pool`

Operate and scale a multi-instance game/utility pool across local and online spillover nodes (#6285):

```
id host pool status <ROOT> [--app-id <APP_ID>] [--json]
id host pool spawn <ROOT> <APP_ID> [--world-id <ID>] [--title <TITLE>]
                   [--max-players <N>] [--shape <SHAPE>] [--persistence <CLASS>] [--json]
id host pool route <ROOT> <APP_ID> [--role <ROLE>] [--journal-tip <N>] [--json]
id host pool scale <ROOT> <APP_ID> [--journal-tip <N>] [--overload <LEVEL>] [--json]
id host pool peers <ROOT> [--add <PEER>] [--key-hex <HEX>] [--journal-tip <N>] [--json]
id host pool drain <ROOT> [--instance-id <ID>] [--idle-ms <MS>] [--json]
```

- `status` — show live instances, utilization, overload level, and spillover peers, optionally filtered by `--app-id`.
- `spawn` — spawn a new local instance in the pool. Defaults: `--max-players 4`, `--shape community-hub` (`solo-lan`, `friend-ticket`, `community-hub`, `hosted-backstop`), `--persistence autosaved` (`ephemeral`, `autosaved`, `pinned`).
- `route` — route a participant (`--role player` default, or `spectator`) onto a local instance, replica, or spillover peer using `--journal-tip` (default `0`) for spillover eligibility.
- `scale` — evaluate deterministic scaling decisions for `<APP_ID>` at `--journal-tip` (default `0`), with optional `--overload` override (`healthy`, `warning`, `critical`, `refusing_new_work`).
- `peers` — list or register spillover peers (`--add <PEER>` with 64-char hex Ed25519 verifying key `--key-hex <HEX>`, evaluated against `--journal-tip`, default `0`).
- `drain` — drain idle non-permanent instances (optionally targeting `--instance-id <ID>` or simulating idle age with `--idle-ms <MS>`).

Worked example (toy data):

```
$ id host list /srv/id-root
demo   asleep  1.2 MB  2026-11-20T09:14:02Z
$ id host run /srv/id-root --start demo
$ id host pin /srv/id-root demo
$ id host stop /srv/id-root demo
```

The census shows `demo` asleep; `run` brings the host up and starts it; `pin` keeps it from being closed for idleness while the host serves; `stop` drains it back to asleep.

## `id nav` — native graph navigation

```
id nav <OP> <TARGET> [--graph <FILE>] [--edge <KIND>]... [--direction <DIR>]
       [--cursor <CURSOR>] [--page-size <N>] [--to <NODE>] [--max-depth <N>] [--json]
       [--board-store <PATH> --board <HASH> [--hide <HASH>]... [--mute <KEY>]...]
```

`nav` is the CLI surface of the native graph navigation API (#7612; API v1 as landed in #15469). It walks one of two graphs:

- **A graph snapshot**, given with `--graph`: a JSON file of `nodes`, `edges`, and the viewer's `hidden` ids.
- **This node's note graph**, when `--graph` is absent: the event store named by the global `--event-store` (or the default store) projected by `LocalEvents::note_navigation` (#7612 slice 3). It holds the notes this node's key may read under the #5678 read order (a note's recorded policy, else public; a group grant admits roster members), each note's versions and authors, and the `references` edges asserted by current head revisions, each link pinned to a version when it pins one. A node or edge is ordered by the first receipt time of the event that made it; events stored before receipt times were recorded sort after every timestamped one, by event ID. Note node IDs are the note's stable ID in hex; versions are `version:<revision hex>` and authors `actor:<key hex>`. A note the node may not read leaves no node, edge or link behind.

With `--board-store`, one board joins the note graph (#19603). The path is a durable board receipt store (`BoardReceiptStore`, #19709): `id nav` rebuilds the verified board graph from it, composes the view of `--board` with your personal layer (`--hide` objects, `--mute` authors), and adds only what that view shows: the board, its visible posts (`post`) and replies (`reply`), their authors, `contains` edges along complete visible parent chains, and `shared-as` and exact-version `anchored-to` links only to notes already in the note graph. Board node IDs are the record's content hash; nodes are ordered by first durable receipt. A reply whose parent is hidden stays visible but gains no containment edge. A stored record whose references the store never received stays out and is logged. The store must already exist, and `--board-store` cannot be combined with `--graph`. `id mcp serve --nav` takes the same `--board-store`, `--board`, `--hide` and `--mute` flags, so the `id_nav` agent tool walks the same graph.

The arguments map one-to-one onto the wire request (`id_core::graph::navigation_wire::WireRequest`), and the CLI runs the same executor as the script/API and agent surfaces, so answers match them item for item; only the printing differs. The agent surface is the read-only `id_nav` tool of `id mcp serve --nav` (see [MCP](mcp.md)): its arguments are the wire request (`op` takes the wire names `threads-for-object` and `history-for-object` for `threads` and `history`), and its result text is the JSON `id nav --json` prints over the same store.

The five operations:

| Op          | Meaning                                            |
| ----------- | -------------------------------------------------- |
| `neighbors` | The edges at a node and the node at each far end.  |
| `backlinks` | The content that points at a node.                 |
| `threads`   | The discussion threads a node takes part in.       |
| `history`   | A node's edit states and forks.                    |
| `path`      | The shortest path to `--to`, within a depth bound. |

Flags:

| Flag            | Argument | Default          | Meaning                                                                                     |
| --------------- | -------- | ---------------- | ------------------------------------------------------------------------------------------- |
| `--graph`       | `FILE`   | the event store  | The graph snapshot JSON file. Without it, the note graph of this node's event store.        |
| `--edge`        | `KIND`   | all kinds        | Follow only this edge kind, by record name such as `references` or `shared-as`. Repeatable. |
| `--direction`   | `DIR`    | `both`           | `out`, `in`, or `both`.                                                                     |
| `--cursor`      | `CURSOR` | none             | Resume after this cursor, from the `next:` line of an earlier page.                         |
| `--page-size`   | `N`      | executor default | Items per page.                                                                             |
| `--to`          | `NODE`   | none             | For `path`: the node the path should reach.                                                 |
| `--max-depth`   | `N`      | none             | For `path`: the deepest walk to try.                                                        |
| `--json`        | none     | off              | Print the answer as JSON, exactly as the API returns it.                                    |
| `--board-store` | `PATH`   | none             | A durable board receipt store; the view of `--board` joins the note graph. Needs `--board`. |
| `--board`       | `HASH`   | none             | The board root hash whose view `--board-store` adds.                                        |
| `--hide`        | `HASH`   | none             | Hide this board object from your view of `--board`. Repeatable.                             |
| `--mute`        | `KEY`    | none             | Mute this author (public key hex) on `--board`. Repeatable.                                 |

Paging is explicit: a page ends with a `next:` cursor line to pass back with `--cursor`, and a bound that cut a result is named in the output, never silent.

Worked example (toy data):

```
$ id nav neighbors NOTE --graph graph.json
$ id nav backlinks NOTE --graph graph.json --edge references
$ id nav path NOTE --to REPLY --max-depth 4 --graph graph.json --json
$ id nav backlinks NOTE_ID_HEX
```

## `id nav-export` — export a nav snapshot envelope

```
id nav-export [--out <FILE>]
```

`nav-export` (#32882) exports this node's note graph from `--event-store` (or the default event store) as a stamped `NavSnapshotEnvelope` JSON document for the hosted `id.nav` executor (`id_core::graph::navigation_wire::NavSnapshotEnvelope`). It projects the exact same `LocalEvents::note_navigation` graph that `id nav` walks over the store, serialized in the `--graph` wire form (`WireGraph`) with an empty `hidden` set (because the projection already enforces this node's read visibility).

| Flag    | Argument | Default | Meaning                                                            |
| ------- | -------- | ------- | ------------------------------------------------------------------ |
| `--out` | `FILE`   | stdout  | Write the serialized `NavSnapshotEnvelope` JSON to `FILE` instead. |

Envelope fields (`NavSnapshotEnvelope`):

- `snapshot_version`: integer format version (`NAV_SNAPSHOT_VERSION = 1`).
- `exported_at`: export timestamp in Unix seconds (`u64`).
- `graph`: the serialized `WireGraph` (`nodes`, `edges`, `hidden`).

Worked example (toy data):

```
$ id nav-export --out snapshot.json
$ id nav-export | jq '.snapshot_version'
1
```

## Canonical living specifications and CI

- **Host & navigation CLI sources:** [`cli/host.rs`](../../crates/id-cli/src/cli/host.rs) (`HostCommand`, 28 variants), [`cli/nav.rs`](../../crates/id-cli/src/cli/nav.rs), [`cli/mod.rs`](../../crates/id-cli/src/cli/mod.rs), and [`navigation_wire.rs`](../../crates/id-core/src/graph/navigation_wire.rs) (`NavSnapshotEnvelope`, `NAV_SNAPSHOT_VERSION = 1`).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) specifies guest capability `wants` declarations, ceilings, and provider side-contracts enforced by hosted worlds.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary for worlds managed by `id host` (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
