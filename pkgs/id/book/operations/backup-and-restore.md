# Backup, restore and data directories

A node's whole state lives in its data directory. This chapter names every part of that directory, states which parts are the record and which parts can be derived again, and gives the restore shape that follows from the code. Whole-node `IDBUNDLE/2` backup and restore are shipped under `id backup` (`create`, `verify`, `restore`, `push`, `pull`) and `id restore` ([`crates/id-cli/src/cli/backup.rs`](../../crates/id-cli/src/cli/backup.rs), #22035), using [`id_store::node_backup`](../../crates/id-store/src/node_backup/archive.rs) for consistent online archiving and optional `BagIt` v1.0 verification. Narrower per-world and key verbs also exist: `id world journal backup <DIR> <OUT>` for one world's journal, `id host export` and `id host import` for one world under a world host (see [Moving one hosted world: export and import](#moving-one-hosted-world-export-and-import)), and the key export commands in [Groups, documents, claims and keys](../reference/cli-groups-identity.md). The manual file-copy layout below describes the underlying data directory for operators who also inspect or copy files directly.

The store formats themselves are in [Data stores and schemas](../reference/data-stores.md). Running the node is in [Running a node: serve, worlds and the hosted edition](services.md).

## Where the data directory is

| How the node was started   | Data directory                                                                             |
| -------------------------- | ------------------------------------------------------------------------------------------ |
| No global flags            | The current working directory.                                                             |
| `--data-dir <DIR>`         | `<DIR>`, created if missing.                                                               |
| `--new [<NAME>]`           | `.iroh/<NAME>/` under the current directory; a random 8-hex name when `<NAME>` is omitted. |
| `--ephemeral` (serve only) | No store on disk. The store is in memory and is lost at exit. There is nothing to back up. |

All paths below are relative to the data directory, because the process changes directory into it at startup.

## The directory, item by item

| Path                                                           | What it is                                                                                                                                                                                                                                                                                                                                                                                                             | Back it up?                                                                                                                                                                                                                                                                                                   |
| -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `.iroh-store/`                                                 | The blob and name store: iroh-blobs `FsStore` (redb plus data files). The iroh-docs store sits under `.iroh-store/docs/`. This is the content-addressed store: a name points at an immutable blob hash, and the blob bytes are the file content.                                                                                                                                                                       | Yes. This is the record for stored files.                                                                                                                                                                                                                                                                     |
| `.iroh-key`                                                    | The node key file. The keypair for this node's identity. A second file, `.iroh-key-client`, holds the client key where a client identity exists.                                                                                                                                                                                                                                                                       | Yes, **separately from `id backup create`**. `id_store::node_backup` deliberately skips `.iroh-key*` (`is_skipped_filename` in `crates/id-store/src/node_backup/archive.rs`, which also skips `.iroh-serve.lock`, `.backup-stage-*`, `.restore-staging-*`, `.restore-backup-*`, and case-insensitive `*.tmp`/`*.lock` files) so private keys and transient lock/staging files are not placed in `.idb2` archives. Losing the key loses the identity; keep the separate copy access-controlled. |
| `.iroh-serve.lock`                                             | The serve lock, present while a serve process owns the directory. Constant `SERVE_LOCK` in `id-core`.                                                                                                                                                                                                                                                                                                                  | No. It is runtime state, recreated by the next serve, and `id backup create` skips it automatically (along with `.backup-stage-*`, `.restore-staging-*`, `.restore-backup-*`, and case-insensitive `*.tmp`/`*.lock` files via `is_skipped_filename`). Do not copy it into a backup as a record, and do not expect it in a restored directory.                                                                                                                                                                 |
| `.iroh-allowed`                                                | Optional plain-text file, one node ID per line, naming nodes allowed to write the store in addition to `--allow-node <IDS>` and this machine's own keys.                                                                                                                                                                                                                                                               | Yes, if present. It is operator configuration that exists nowhere else.                                                                                                                                                                                                                                       |
| `groups.jsonl`                                                 | The default group log for the `group`, `delegate` and `revoke` commands. The global flag `--groups-log <FILE>` moves it; a relative path is relative to the data directory.                                                                                                                                                                                                                                            | Yes. Group membership and delegation history live here.                                                                                                                                                                                                                                                       |
| `events/`                                                      | The default event-store directory for the `doc`, `claim` and `writer-sets` commands. The global flag `--event-store <DIR>` moves it; a relative path is relative to the data directory. Inside it, the event store file is `events.redb`, format marker `id.events.store.v9`.                                                                                                                                          | Yes. Documents, claims and writer sets live here.                                                                                                                                                                                                                                                             |
| `.game-persistence.redb`                                       | Game and utility instance persistence `redb` store (`DEFAULT_GAME_PERSISTENCE_FILE_NAME`, schema v1 in `id-store::instance_persistence`, #22304, #18437): registered instances, policy audit history, epoch-fenced auto-save checkpoints, and deterministic replay tapes. Managed by `id instance {list, policy, autosave, replay}` and compacted in place by `id compact --redb` (`crates/id-cli/src/cli/backup.rs`). | Yes, if present. `id backup create` stages and verifies it online; `id restore --no-auto-pin` converts imported `PinnedPermanent` instances to `AutoSaved` with an audited transition record.                                                                                                                 |
| `.identity.redb`                                               | Web client identity and session `redb` store opened beside `.iroh-key` when serving the web UI (`crates/id-cli/src/commands/serve.rs`, `crates/id-web`).                                                                                                                                                                                                                                                               | Yes, if present. `id backup create` stages and verifies all top-level `.redb` stores online (`crates/id-store/src/node_backup/archive.rs`) and `id compact --redb` compacts them (`compact.rs`).                                                                                                              |
| `.default-home.redb`                                           | Default `id` Layout View (`DefaultHomeState`) embedded `redb` store (`crates/id-store/src/default_home_store.rs`, sibling to `.identity.redb`): BLAKE3 content-addressed blobs, home stream, and session state.                                                                                                                                                                                                        | Yes, if present. Staged and verified online by `id backup create` and compacted by `id compact --redb`.                                                                                                                                                                                                       |
| `.grants.redb`                                                 | Selective-sharing `GrantSetSnapshot` embedded `redb` store (`crates/id-store/src/grant_store.rs`), keyed by owner identity key.                                                                                                                                                                                                                                                                                        | Yes, if present. Staged and verified online by `id backup create` and compacted by `id compact --redb`.                                                                                                                                                                                                       |
| `.iroh-meta/registry.json`                                     | The tag registry: namespace records for the tag store (global, node-private and custom paired namespaces) plus a one-time migration marker. Registry format version `1`.                                                                                                                                                                                                                                               | Yes. Tags themselves live in the iroh-docs namespaces under `.iroh-store/docs/`; the registry records which namespaces exist. Back it up together with `.iroh-store/`, never instead of it.                                                                                                                   |
| `hash.metadata`, `hash.metadata.<snapshot-digest hex>`         | Blob-migration metadata sidecars (`id-store::sidecar_snapshot`, #30278): the mutable head `hash.metadata` plus immutable hex-digest snapshots. Collected explicitly by `is_sidecar_snapshot_filename` in `crates/id-store/src/node_backup/archive.rs` as node metadata.                                                                                                                                                | Yes, if present. `id backup create` archives both the mutable head and immutable sidecar snapshots so restore preserves blob-migration metadata.                                                                                                                                                              |
| `.id-worlds/<NAME>/`                                           | One directory per hosted world, named by `--world-name <NAME>` (default world name `lobby`). Holds the world's journal and its checkpoints: the signed, ordered record of world inputs and the folded state snapshots the host trims to every `--world-checkpoint-every <N>` events (default `1000`; `0` never trims).                                                                                                 | Yes, for every world the node hosts. A world's journal is its record; see below.                                                                                                                                                                                                                              |
| `.id-keyset.jsonl`, `.id-keyset-client.jsonl`                  | Keyset records: device enrolment, guardians, rotation and recovery state for the account keyset.                                                                                                                                                                                                                                                                                                                       | Yes, if present.                                                                                                                                                                                                                                                                                              |
| `directory.jsonl`                                              | The directory journal: one JSON `DirectoryEntry` per line. Server-config provisioning persists `directory.jsonl` beside `groups.jsonl` (`--groups-log`, via `server_config_directory_path` in `crates/id-cli/src/commands/serve/startup.rs`, #5119), and each durable world also loads `.id-worlds/<name>/directory.jsonl`.                                                                                            | Yes, if the node runs with a server config or durable worlds.                                                                                                                                                                                                                                                 |
| Gallery directory (`--gallery-dir <DIR>`, or `ID_GALLERY_DIR`) | Verified `<content-hash>.idpb` bundle files plus an `operator/` subdirectory holding collections, tags and admission decisions. The directory is wherever the operator put it; it is not inside the data directory by default.                                                                                                                                                                                         | Yes, if the node serves a gallery. Back up the directory the flag points at.                                                                                                                                                                                                                                  |

Files a node writes outside the data directory, and therefore outside a data-directory backup: the log file named by `ID_LOG_FILE` (operator logging, not node state), the compiled-world cache named by `ID_WORLD_COMPILE_CACHE_DIR` (derivable; see below), and the gallery directory above.

## What is the record, and what is derivable

**The store is the record.** Blobs are content-addressed: the hash is computed from the bytes, so a blob either matches its hash or is corrupt, and no index can invent a blob that is not there. Names and tags point at hashes. Copying `.iroh-store/` copies the files; copying any index, cache or listing without it copies pointers to content the restore will not have.

Derivable or replaceable, and therefore not backup-critical:

- **Blob bytes that other nodes hold.** A blob can be fetched again from a peer that has it, by hash, with `id get-hash <HASH> <OUTPUT>` or by name from a remote node. That is replication, not backup: it works only while a peer holding the blob is reachable, and this book does not present it as a substitute for a copy the operator controls.
- **The compiled-world cache** (`ID_WORLD_COMPILE_CACHE_DIR`). Compiled modules are produced from Roc source or precompiled modules by compiling again. Losing the cache costs compile time, not state.
- **A world's folded state, given its journal and checkpoints.** World state is a fold over the journal. The journal plus the module rebuild the state by replay; a checkpoint is a saved fold at one point in that journal, so replay after a checkpoint starts there instead of at event one. That is why the journal and checkpoints are the backup, and a memory image of a running world is not a backup format at all.
- **The serve lock, web assets and the book.** The lock is runtime state. Web assets are embedded in the binary at compile time. Neither is node data.
- **Search or listing output.** Anything `id list`, `id find` or `id search` prints is computed from the store at call time.

Not derivable, and therefore the backup itself: `.iroh-store/`, `.iroh-key` (and `.iroh-key-client` where present), `groups.jsonl`, `directory.jsonl` where present, `events/`, `.game-persistence.redb`, `.identity.redb`, `.default-home.redb`, and `.grants.redb` where present, `.iroh-meta/registry.json`, `hash.metadata` and `hash.metadata.<snapshot-digest hex>` sidecars where present, each `.id-worlds/<NAME>/`, the keyset files where present, `.iroh-allowed` where present, and the server-config TOML file itself, which lives wherever the operator put it.

## Backing up: the manual shape

Prefer `id backup create -o <ARCHIVE.idb2> [--data-dir <DIR>] [--node-id <ID>] [--backup-id <ID>] [--bagit-dir <DIR>] [--json]` and `id backup verify <ARCHIVE.idb2> [--bagit-dir <DIR>] [--json]` for consistent online whole-node backups (`id_store::node_backup`, #22035), `id backup push <ARCHIVE> --url <URL> [--token <TOKEN>] [--json]` and `id backup pull <BACKUP_ID> -o <OUTPUT> --url <URL> [--expected-blake3 <HEX>] [--token <TOKEN>] [--json]` to exchange verified archives with a hosted backup service (`crates/id-cli/src/cli/backup.rs`), `id backup restore` / `id restore` to verify and restore into a target directory, and `id compact --redb [--data-dir <DIR>]` (`id_store::node_backup::compact_node_redb_stores`) to reclaim free pages across `.redb` stores (see [Backup, restore, and instance commands](../reference/cli.md#backup-restore-and-instance-commands) for full flag tables, including `id instance` inspection of `.game-persistence.redb`). If taking a raw filesystem copy instead:

1. Stop the serve process for the data directory before copying raw files. The store is a single-opener redb database and the world journals are append-only files a running host is writing; a raw copy taken under a running serve is a copy of files in motion (use `id backup create` when an online snapshot is needed).
2. Copy the whole data directory, including hidden files. In a toy example with invented names:

```text
cp -a toy-node/ toy-node-backup-01/
```

3. Copy, separately, the files that live outside the data directory and belong to this node: the server-config TOML (if the node uses one), its `directory.jsonl` (see the table above), and the gallery directory (if the node serves one).
4. Verify the copy holds the items in the table: `.iroh-store/`, `.iroh-key`, `groups.jsonl`, `directory.jsonl`, `events/`, `.game-persistence.redb`, `.identity.redb`, `.default-home.redb`, `.grants.redb`, `.iroh-meta/registry.json`, `hash.metadata*` sidecars, and `.id-worlds/` where those exist. A backup missing `.iroh-key` is a backup of content without its identity.

For one world's journal only, there is a real verb:

```text
id world journal check <DIR>
id world journal backup <DIR> <OUT>
```

`journal backup` requires the output path `<OUT>` to not already exist, and it checks the journal first: a journal that fails `journal check` is not backed up by this verb. `journal check` exits non-zero when the journal is invalid or was written in a newer format than the binary reads. See [World commands: administering and verifying](../reference/cli-worlds-admin.md).

Keys have their own export path, separate from file copying: `id key export <OUTPUT>` writes a key file (passphrases are hidden prompts, never flags), `id key export-seed` prints a 24-word phrase once and writes no file, and `id key import <INPUT>` and `id key import-seed` reverse them. The `--client` flag selects the client key. Details are in [Groups, documents, claims and keys](../reference/cli-groups-identity.md).

## Restoring: the manual shape

Prefer `id backup restore <ARCHIVE.idb2> --target <DIR>` (or its top-level alias `id restore <ARCHIVE.idb2> --target <DIR>`) for verified whole-node `IDBUNDLE/2` restores (`crates/id-cli/src/cli/backup.rs`, #22035; supports `--allow-overwrite`, `--no-auto-pin`, `--bagit-dir`, `--dry-run`, and `--json`). `restore_node_backup` (`crates/id-store/src/node_backup/archive.rs`) stream-extracts entries into `.restore-staging-<pid>-<nonce>`, verifies every `.redb` store (including BLAKE3 checks on `.game-persistence.redb` via `GamePersistenceStore::export_snapshot`) and every `journal.jsonl`/`directory.jsonl` file before atomically swapping into `--target`, moving any existing `--allow-overwrite` directory to `.restore-backup-<pid>-<nonce>` and rolling it back if the final rename fails. The steps below are the manual raw-copy fallback for a filesystem backup taken without `id backup create`; test on a toy node first.

1. Install an `id` binary of a build that reads the backed-up formats. Format versions are real constraints here: an event store at `id.events.store.v9` is read by a binary that knows v9 (v8 is also accepted by the current code); a world journal written in a newer format than the binary reads fails `journal check`. An old store binary is a known failure shape in the other direction too; see [Troubleshooting](troubleshooting.md).
2. Place the copied data directory where the restored node will run, with the hidden files intact and the key files access-controlled.
3. Do not restore `.iroh-serve.lock` as a live lock. A valid copied lock is reclaimed only when the local liveness probe identifies its recorded owner as dead. A copied PID may name an unrelated live local process, an old lock may lack a start time, a malformed lock cannot be parsed, and non-Unix platforms do not reclaim automatically. Before starting the restored node, stop or prevent concurrent starts, confirm no process owns the restored data directory, then remove the copied `.iroh-serve.lock` only; leave `.iroh-serve.lock.guard` intact. See [Troubleshooting](troubleshooting.md) for the stale-lock path and its manual-removal fallback.
4. Start the node pointed at the restored directory:

```text
id --data-dir toy-node-restored serve --web
```

5. Check the restore before declaring it done: `id --data-dir <DIR> list` names the stored files, `id world journal check <DIR>` passes for each hosted world directory the node must serve, and a known file fetched by name matches the content the operator expects. A serve that starts is not, by itself, proof that the right directory was restored.

Restoring a single world journal backup made by `id world journal backup <DIR> <OUT>` into a world directory is **unverified**: the surveys record the backup verb and the check verb, and no restore or import verb for a journal backup file. This book does not invent one.

## Moving one hosted world: export and import

A world host (`id host`) can write one world to a single signed file and restore that file into another host root. This is the one restore path for a world journal that the code ships. It covers one world at a time, not a whole node.

1. On the source host, print the host's signing key with `id host key <ROOT>`. The key is created on first use as `<ROOT>/host.key`, readable by its owner only. Keep the printed hex: the restore checks every file against it.
2. With the host running (`id host run <ROOT>`, or a node serving the root with `id serve --world-host`, whose root is `.id-worlds` under its data directory), start the world, because only a world the host holds live can be exported: `id host start <ROOT> <WORLD>`.
3. Write the export: `id host export <ROOT> <WORLD> <FILE>`. The command refuses a `<FILE>` that already exists, writes to a hidden partial file first and renames it into place only when the whole export is on disk.
4. Copy `<FILE>` to the machine that will host the world.
5. Restore it: `id host import <NEW_ROOT> <FILE> --source <KEY_HEX>`, with the hex from step 1. The import refuses a file signed by another key, a file with a changed or missing byte, a cut file, a world name already recorded in `<NEW_ROOT>`, and — under the [world-archive contract](../design/world-archive-contract.md) §3.4 — an export of a world that was deleted from `<NEW_ROOT>`, when the root's deletion tombstone stands at or beyond the export's journal head: deletion is not undone by restoring the deleted world, or an earlier state of it, into the root that deleted it. Nothing is written into the root unless every check passes; a failed import leaves no world directory behind.
6. Run a host on the new root (`id host run <NEW_ROOT>`), start the restored world with `id host start <NEW_ROOT> <WORLD>` and run `id host inspect <NEW_ROOT> <WORLD>` to confirm it opens.

```text
id host key hosts/a
id host run hosts/a          # in its own terminal
id host start hosts/a alpha
id host export hosts/a alpha alpha.idworld
id host import hosts/b alpha.idworld --source <KEY_HEX>
id host run hosts/b          # in its own terminal
id host start hosts/b alpha
```

`export` talks to the running host through its control socket. `import` uses the socket when a host is running on the target root and writes the root directly when none is. The restored world carries its journal, its directory and its module files, and its journal bytes are identical to the source's.

### Moving a world for good: migrate-out

`export` copies a world while it keeps serving, so the copy goes stale as soon as the source takes another write. To move a world from one host to another for good (#20627), use `id host migrate-out <ROOT> <WORLD> <FILE>` on the source host instead of steps 2 and 3. It stops the world, records it archived so nothing wakes or writes it, and exports it, so the file holds every write the source ever accepted. The source records the handoff and refuses to `restore` the world afterwards. Then copy the file and import it on the target as in steps 4 to 6.

- **A transfer failed:** run `migrate-out` again with a new file name. It exports the same journal head again.
- **The move is called off:** run `id host abort-migration <ROOT> <WORLD>` on the source, and only if the target never imported the world. The source then serves it again.
- **The move is done:** keep the archived world on the source as a cold copy, or delete it with `id host delete-world`.

For 3-phase atomic moves with explicit handoff receipts and rollback (#20627, `HostMigrateCommand` in [`crates/id-cli/src/cli/host.rs`](../../crates/id-cli/src/cli/host.rs)), `id host migrate` provides both a single-command same-machine flow (`id host migrate run <FROM_ROOT> <WORLD> <TO_ROOT> [--bundle <FILE>] [--keep-bundle] [--start-target] [--resume]`) and split cross-host phases: `id host migrate prepare <ROOT> <WORLD> <FILE> [--receipt <FILE>]` (quiesces/drains the source world and writes the signed export plus receipt JSON), `id host migrate apply <ROOT> <FILE> --receipt <FILE> [--start] [--resume]` (verifies the signed export against the receipt, enforces collision/tombstone refusal, and atomically imports), `id host migrate commit <ROOT> <WORLD> --receipt <FILE>` (archives the drained source world to prevent split-brain), and `id host migrate rollback <ROOT> <WORLD> --receipt <FILE>` (restores prior wake mode and restarts the source world if target apply failed before commit).

People and apps that reach the world by the old host's address need the new address; nothing in the world records which host serves it.

## Scheduled snapshots of hosted worlds

A running world host can take these exports on a schedule and prune old ones. Scheduled snapshots are off until you set a policy.

- **Host-wide default:** `id host snapshots <ROOT> --every 6h --keep 7` takes a set of every live world every six hours and keeps the newest seven. Add `--max-age 30d` to also drop sets older than thirty days. The newest set is always kept.
- **One world:** `id host snapshots <ROOT> --world <WORLD> --every 1h --keep 24` gives that world its own policy. `--off` turns its snapshots off, and `--inherit` makes it follow the host default again.
- **Show:** `id host snapshots <ROOT>` prints the host default; add `--world <WORLD>` to see that world's policy and the sets on disk.

The command reaches the running host through its control socket, or edits the host file when no host is running. A host checks once a minute which live worlds are due. It needs its signing key (`id host key`), as a manual export does.

Sets live in `<ROOT>/.snapshots/<WORLD>/`, or under the `snapshot_dir` the host file names, which must be an absolute path such as another disk. Each set is one export file named `<unix seconds>-<journal entries>.idexport`, so it restores with `id host import` exactly as above. Only live worlds get new sets: an asleep or archived world cannot change, so its newest set stays current. When a world's journal has not grown since its newest set, the new set replaces that one instead of adding a copy. Pruning removes whole set files and never touches a journal. `id host list` shows each world's set count and bytes (`snapshots=<sets>:<bytes>`) and adds the bytes to each lifecycle state's total.

## Checking that a hosted world restores: restore drills

An export or a snapshot set is only a backup once it has been restored. `id host drill <ROOT> <WORLD>` checks that for one world, on the machine that hosts it:

1. It replays the world from `<ROOT>/<WORLD>` and exports it, signed with `<ROOT>/host.key`.
2. It restores the export into a scratch world in a temporary directory outside every data root, and replays that.
3. It compares the two. The drill passes when the restored journal is byte-identical to the source journal and both replays agree on sequence, journal entries, replayed inputs, active module and program state.

The scratch world is never adopted into the host file and is removed afterwards. The source world's journal is read, not written. Drill a world that is asleep or archived: a world a running host holds live has its journal locked, so the drill cannot open it and fails at its first stage.

Every attempt, pass or fail, is appended as one JSON line to `<ROOT>/.drills.jsonl`, oldest first, and that file is never rewritten. A line holds the time, the world, the outcome, the stage that decided it (`compare` for a finished round trip, otherwise `open-source`, `export`, `restore` or `reopen`), both replay fingerprints, whether the journals were identical, the fields that disagreed, the export's entry count, and the error when there was one. A failed drill exits non-zero after recording, so a script or timer can act on it. `--json` prints the record instead of the one-line summary.

Drills run when the operator runs them; a built-in schedule is not built yet (#13744), so run them from your own timer. `id host drill-all <ROOT>` is the entrypoint a timer should invoke: it drills every world the host file records, records every attempt, keeps going past a failed world, and exits non-zero naming the worlds whose drills failed.

`id host drill-status <ROOT> [<WORLD>] [--max-age <DURATION>]` is the alarm for when no recent drill has passed. It reads `.drills.jsonl` and prints one line per world (every world the host file records, plus every world a deletion tombstone names, or just `<WORLD>`): `fresh` or `stale`, how long ago the newest passing drill finished, and how long ago the newest attempt finished and how it ended. A world is fresh when a drill passed within `--max-age` (default `7d`); a later failed drill is shown but does not cancel a pass still inside the window. It exits non-zero and names the stale worlds when any world has no recent pass, including one that has never been drilled, so a monitor can run it on its own schedule. It only reads the record and never runs a drill. A deleted world reads `deleted`, not `stale`, and never fails the alarm.

### Preview a drill plan without running anything

The [offline drill-plan example](../../crates/id-worlds/examples/drill_plan_preview.rs)
lets you check the cadence and per-run cap using a synthetic JSON fixture. It
does not open a host data root, read keys, install a timer, or run a drill.
For example, save the following as `pkgs/id/drill-preview.json` in a
disposable checkout or scratch branch you will dispatch:

```json
{ "now_secs": 1000000, "worlds": ["alpha", "beta"], "records": [], "max_per_run": 1 }
```

Run the example with Fleet on the ref containing that synthetic file:

```sh
ref=YOUR_PUSHED_SHA
fleet queue dispatch --repo developing-today/code --ref "$ref" \
  --command 'nix develop --accept-flake-config ./pkgs/id --command bash -c "cd pkgs/id && CARGO_INCREMENTAL=0 cargo run --locked -p id-worlds --example drill_plan_preview -- drill-preview.json"' \
  --dispatch --json
```

This fixture recommends `alpha` under `run_now` and puts `beta` under
`deferred` because the cap is one. `next_run_at_secs` is `1000000`: the
planner has work due at the fixture clock. With no work due it reports the
soonest upcoming timestamp, or `null` when nothing remains to schedule.
`drills_started` is always zero. A preview is not evidence that any backup
is restorable.

## What a recovery check proves

Use the check that matches the failure you are preparing for. A passing
in-place reopen, a simulated storage fault, and a restore from another host
answer different questions.

| Failure to cover                                 | Evidence to collect                                                                                                                                                                                                                                                             | What a pass does not establish                                                                 |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Local redb process or storage failure            | Replay the [redb fault corpus](../../tests/crash/main.rs) or reopen a stopped fixture. Compare the last acknowledged operations with the recovered prefix. The fault harness varies which unsynced writes survive, rather than merely restarting cleanly.                       | Recovery of files that disappeared with the machine, or safety on every physical device.       |
| Portable world recovery                          | Use the [host drill](#checking-that-a-hosted-world-restores-restore-drills) for a local replay comparison. For loss of a machine, restore the retained signed export on a fresh permitted host and compare its journal fingerprint and expected objects with a saved inventory. | A different backend's physical WAL or the contents of worlds outside the export.               |
| A genuine SQLite WAL database used by an adapter | Use a consistent SQLite-aware backup and run a separate restore drill at a recorded recovery point. SQLite documents that [the WAL is part of the database state](https://www.sqlite.org/wal.html); copying the main file alone is not proof of a consistent recovery.          | An equivalent off-box recovery point for redb or a reason to change the hosted backend choice. |

Prioritize an isolated off-box restore over changing engines. Record the
export's revision or frontier, last acknowledged operation, restored
fingerprint and the location tested. If the artifact is missing or only the
source reopened, mark off-box recovery as unverified. The
[ID operations research plan](../research/research-operations.md) tracks the
broader cross-backend comparison.

## Deleting one hosted world

`id host delete-world <ROOT> <WORLD>` deletes a world everywhere the host holds it, under the [world-archive contract](../design/world-archive-contract.md) §3. It first exports the live journal, signed by the host key, and appends the deletion tombstone — the world's identity, journal head and journal digest from that export's manifest — to `.drills.jsonl`; a deletion that cannot record its tombstone does not proceed. Then it removes every snapshot set the host holds for the world, the world's live directory, and the host file's record of it. The drill record is only ever appended to, so the audit trail shows the world was drilled, then deleted, in that order. Exports the owner copied off the host are outside its reach; the tombstone is the contract's answer for those copies. Like the drills, it acts on the data root directly: stop the host first.

## The hosted edition

Declarative production deployment for `pkgs/id/hosted-worker` uses `wrangler.deploy.toml` and `.github/workflows/id-hosted-worker-deploy.yml` (#27686; local `wrangler.toml` remains fail-closed under `workerd`; see [The hosted Worker](../reference/hosted-worker.md) and [Running a node: serve, worlds and the hosted edition](services.md)). In that deployment, the central control plane lives in the provisioned Cloudflare D1 database `TENANCY_DB` (`tenancy/migrations/0001`–`0005`, `meta.schema_version = 5`), while `wrangler.deploy.toml` provisions four SQLite-backed Durable Object bindings (`USERS` / `UserDO` with per-user SQLite tables at `SCHEMA_VERSION = 3`, `TENANT_OPS` / `TenantOpsDO`, `PUBLIC_PLANE` / `PublicPlaneDO`, and `BLOB_HOLDERS` / `BlobHolderDO`), `[vars] REGISTRY_CACHE_TTL_MS = "30000"` (#29625), and US/EU R2 bindings (`BLOBS_US`, `WORLD_BLOBS_US`, `BLOBS_EU`, `WORLD_BLOBS_EU`; `BLOBS_FEDRAMP` and `WORLD_BLOBS_FEDRAMP` remain omitted from `wrangler.deploy.toml` due to account entitlement, and `src/routing.ts` chooses the bucket from the authoritative jurisdiction). `UserDO` exposes `GET /v1/export` for a full key-value and blob index export, internal migration staging uses `POST /v1/migration/import` (#3404, operator-gated, not a general user restore endpoint), and `src/worker.ts` / `src/migration-operator.ts` expose operator-gated `POST /v1/internal/migrations/{start,resume,abort}` when `MIGRATION_OPERATOR_TOKEN` is configured. **Unverified as an operator backup/restore procedure:** there is still no user-facing restore route corresponding to `GET /v1/export` and no verified end-to-end hosted restore drill. Do not describe hosted export as hosted backup and restore.

## Packaging one permitted snapshot for preservation

For a snapshot already authorized for export, the repository's Python 3 wrapper writes a new BagIt 1.0 directory. It streams only the selected file. ID signatures, BLAKE3 identities, and the original encoding remain inside the unchanged payload. From the repository root:

```sh
python3 pkgs/id/scripts/bagit_snapshot.py permitted-snapshot.idbundle export.bag
(cd export.bag && sha256sum -c manifest-sha256.txt && sha512sum -c manifest-sha512.txt)
```

A recipient can also validate the directory with an independent BagIt reader. Read `data/snapshot` with the original ID importer and apply its usual authorization, signing-key and deletion-tombstone checks; for individual imported signed records, `id-sync::old_bytes::verify_record` (#22976) verifies each record profile-first (legacy JSON `SignedArtifact` or byte-canonical CBOR `Envelope`), preserves its original bytes and BLAKE3 digest immutably, and expresses upgraded projections as `DerivedView`s. BagIt checks transport fixity. It adds no encryption or sender authentication. For an archive leaving the host's custody, wrap it for the recipient first as described in the [world archive contract](../design/world-archive-contract.md). [BagIt format, RFC 8493](https://www.rfc-editor.org/rfc/rfc8493)

For long-term preservation of a journal's maintenance history (witness handovers, prune tombstones, writer fences, and fork resolutions), `id-core::graph::journal_archive` (`IDEA-0687`, #27653, #32413) provides a self-contained offline archive format and verifier that requires no store or network. `JournalArchive::encode` and `JournalArchive::decode` frame the signed genesis `Envelope` and maintenance `GossipRecord` items after the 8-byte magic `JOURNAL_ARCHIVE_MAGIC` (`IDJARC01`), enforcing `MAX_ARCHIVE_RECORDS` (`65_536`) and `MAX_ARCHIVE_ITEM_BYTES` (`256 * 1024`) while rejecting truncated or trailing bytes via `ArchiveError`. `verify_archive(&archive, resolution_policy)` opens and verifies the genesis envelope, replays records in epoch order through `JournalGossipVerifier` regardless of archive order (verifying fork resolutions only when `resolution_policy: Option<ForkResolutionPolicy>` is supplied), and returns an `ArchiveReport` with `journal_id`, `active_epoch`, verified counts (`rotations`, `prunes`, `pruned_through_seq`, `fences`, `resolutions`), `rejected` record positions, `unplaced` records waiting on a missing earlier rotation, and `is_complete()`.

## Canonical living specifications and CI

- **Backup & archive sources:** [`cli/backup.rs`](../../crates/id-cli/src/cli/backup.rs) (`BackupCommand`, `RestoreArgs`, `InstanceCommand`), [`node_backup/archive.rs`](../../crates/id-store/src/node_backup/archive.rs) (`IDBUNDLE/2`, `is_skipped_filename`, `is_sidecar_snapshot_filename`), [`journal_archive.rs`](../../crates/id-core/src/graph/journal_archive.rs) (`JOURNAL_ARCHIVE_MAGIC = b"IDJARC01"`, `MAX_ARCHIVE_RECORDS = 65_536`, `MAX_ARCHIVE_ITEM_BYTES = 256 * 1024`), and [`hosted-worker/wrangler.deploy.toml`](../../hosted-worker/wrangler.deploy.toml) (`TENANCY_DB` migrations `0001`–`0005`, `UserDO` `SCHEMA_VERSION = 3`).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) specifies guest capability `wants` declarations, ceilings, and provider side-contracts for hosted worlds.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary whose journals and checkpoints are preserved by world exports and restore drills (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
