# The id command line

Source: `pkgs/id/src/main.rs` and `pkgs/id/crates/id-cli/src/cli/mod.rs` under https://github.com/developing-today/code/blob/main/pkgs/id/ — provenance only; this chapter is complete without following it.

`id` is a single binary (version `0.1.0`) described in its own help as "An iroh-based peer-to-peer file sharing CLI". This chapter covers the top-level invocation, the six global flags, logging configuration, and exit behaviour. The command families themselves are covered by the sibling reference chapters listed in the command-family map at the end.

## Invocation

```
id [GLOBAL FLAGS] [COMMAND] [COMMAND FLAGS] [ARGUMENTS]
id
id repl [NODE]
id --help
id --version
```

Three invocation rules decide what a bare or lightly-flagged `id` does:

1. **No subcommand starts the REPL.** Running `id` with no subcommand starts the interactive REPL (`src/main.rs`: `None => run_repl(None)`). The REPL is a separate, hand-written parser, not the clap parser documented here; see [The interactive REPL](repl.md).
2. **The remote-node positional rule.** For the file commands, if the first positional argument is a 64-character hex node ID, that argument is consumed as the remote node and the remaining arguments operate on that node. The rule, and its exceptions (`send` takes explicit node arguments; the search family uses `--node`), are specified in [File commands: put, get, find and kin](cli-files.md).
3. **`--no-relay` is per-command, not global.** There is no global `--no-relay`. Each command that can operate on a remote node defines its own `--no-relay` flag, which disables relay servers for that operation and restricts the connection to direct paths. It is defined on `serve`, on every file command, and on the search family.

`id --version` prints two lines: the short version (`id 0.1.0`) and a second line giving the provenance of the embedded defaults, in the form `defaults: file sha256=… mode=append` or the built-in equivalent. The two-line form is the long version installed by `src/main.rs`.

## Global flags

The six global flags are defined with clap `global = true`: each one is accepted at the top level and on every subcommand, before or after the subcommand name. Every command also accepts `-h`/`--help`, and the top level accepts `-V`/`--version`.

| Flag               | Argument          | Default                              | Meaning                                                                                                                                                                                                                                                    |
| ------------------ | ----------------- | ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--debug`          | none (switch)     | off                                  | Enable debug logging. Takes precedence over `--log-level` and over every logging environment variable.                                                                                                                                                     |
| `--log-level`      | `LEVEL`           | none                                 | Set the log level. The help text lists `trace`, `debug`, `info`, `warn`, `error`; the value is not a clap value-enum, so any string reaches the tracing filter. Overrides the logging environment variables, but not `--debug`.                            |
| `-d`, `--data-dir` | `DIR`             | current directory                    | Base directory for `.iroh-store`, `.iroh-key` and `.iroh-serve.lock`. Created if it does not exist. The process changes its working directory into `DIR` at startup. Conflicts with `--new`.                                                               |
| `--new`            | `NAME` (optional) | none                                 | Create a new instance directory `.iroh/<NAME>/` under the current directory and change into it. A missing value means the empty string, which generates a random 8-hex-character name. Fails if the directory already exists. Conflicts with `--data-dir`. |
| `--groups-log`     | `FILE`            | `groups.jsonl` in the data directory | The group log read and appended to by `group`, `delegate` and `revoke`. A relative path is resolved relative to the data directory.                                                                                                                        |
| `--event-store`    | `DIR`             | `events` in the data directory       | The event store read and appended to by `doc`, `claim`, `talk` and `writer-sets`. A relative path is resolved relative to the data directory.                                                                                                              |

Behaviour notes:

- `--data-dir` is the mechanism for running several independent instances on one machine: each instance gets its own data directory, and client commands take the same flag to target a specific instance.
- `--new` validates its name before creating anything: a name containing `/`, `\` or `..` fails with `--new name must be a simple identifier, not a path`. A name whose directory `.iroh/<NAME>/` already exists fails with `instance directory already exists: … (use --data-dir to reuse an existing directory)`.
- A bare `--new` followed by a subcommand name is rewritten before parsing (`normalize_args` in `cli/mod.rs`): `id --new serve` becomes `id --new= serve`, so `serve` is parsed as the subcommand and not swallowed as the instance name. The empty value still means "random name".

Worked example (toy data):

```
$ id --new demo-node put notes.txt
$ id --data-dir .iroh/demo-node list
notes.txt
```

The first command creates `.iroh/demo-node/` and stores `notes.txt` there. Because `--new` refuses to reuse an existing directory, subsequent commands reach that instance with `--data-dir .iroh/demo-node`.

## Log-level resolution

The log level is resolved by hand-written code in `src/main.rs`, not by clap environment fallback. The order is fixed:

1. `--debug` — wins over everything; the level is `debug`.
2. `--log-level <LEVEL>` — the flag value.
3. `RUST_LOG` — if non-empty, it is used verbatim as a tracing `EnvFilter`, so per-module directives such as `debug,mainline::rpc=trace` keep their meaning.
4. `LOG_LEVEL` — the environment value.
5. `DEBUG` — if truthy, the level is `debug`. Truthy means: not empty, not `0`, and not `false` (compared case-insensitively).
6. Default: `warn`.

Blank values count as unset at every step: an empty or whitespace-only `--log-level`, `RUST_LOG` or `LOG_LEVEL` falls through to the next step.

After resolution, `src/main.rs` appends fixed per-module filters that cap a fixed list of noisy modules at `info`, unless the base filter is `trace` or the filter already names that module.

## Structured logging environment

Four further environment variables configure the log output itself. They are read by hand in `src/main.rs` and `src/structured_logging.rs`; none of them is a clap argument.

| Variable            | Values                                                        | Default             | Meaning                                                                                                                                                                                                                                                             |
| ------------------- | ------------------------------------------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ID_LOG_FORMAT`     | `text`, `json`                                                | `text`              | Output format. `json` emits one JSON object per line with span names and fields plus process-local `trace_id` and `span_id`; events without span context use `null` IDs.                                                                                            |
| `ID_LOG_FILE`       | path                                                          | none (stderr only)  | A second destination: events are appended to this file in the same format as the console destination, without ANSI escapes. No size or retention limit is imposed; the writer follows rename-and-create external rotation and must not be used with `copytruncate`. |
| `ID_LOG_FILE_LEVEL` | filter                                                        | the console filter  | An independent filter for the file destination; it accepts anything a tracing `EnvFilter` accepts, for example `debug` or `id=trace,iroh=info`.                                                                                                                     |
| `ID_LOG_TZ`         | IANA name, `UTC`, `local`, or a fixed offset such as `+05:30` | host local timezone | Timezone for log timestamps. Unset and `local` both mean the host local zone.                                                                                                                                                                                       |

Failure behaviour for these variables is warn-and-continue: an unrecognised `ID_LOG_FORMAT` value prints `warning: ID_LOG_FORMAT value not recognized; logs use text format` on stderr and logging continues in text format; an unrecognised `ID_LOG_TZ` value prints `warning: ID_LOG_TZ value not recognized; log timestamps use UTC` and timestamps fall back to UTC; a log file that cannot be opened prints a warning naming the path and the error, and logging continues to stderr only.

## Scripts and pipelines

Pick the output format documented for the subcommand. JSON logging configures diagnostics, not the format of command results.

| Command or setting          | What a script receives                                                                                                                        |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `id graph snapshot`         | A JSON descriptor map on stdout. Parse it as one JSON document, not as NDJSON.                                                                |
| `id graph query`            | A graph query read as JSON from stdin. Supply the query explicitly (for example, `id graph query <query.json`) instead of leaving stdin open. |
| `id get --stdout`, `id cat` | File bytes on stdout. Multiple sources concatenate without a record delimiter; fetch individually when boundaries matter.                     |
| `ID_LOG_FORMAT=json`        | JSON-line tracing events on stderr. Startup warnings and command errors can still be text; do not assume every stderr line is JSON.           |

For example, on a node with a graph store, keep the snapshot payload separate from logs:

```sh
ID_LOG_FORMAT=json id graph snapshot >snapshot.json 2>snapshot.log
```

Check the exit status before using the output file; redirection can create it even when the command fails. Use documented subcommand flags or redirected input for unattended work rather than assuming a global `--json`, `--ndjson`, or automatic prompt suppression. A REPL session has different exit behavior, described below. See [Graph commands](cli-graph.md) and [File commands](cli-files.md) for exact flags and payloads.

## Exit behaviour

`main` returns an `anyhow::Result<()>`, and the exit code follows from that single fact plus clap's own error handling:

| Outcome                                                                                                    | Exit code | Output                             |
| ---------------------------------------------------------------------------------------------------------- | --------- | ---------------------------------- |
| Success                                                                                                    | 0         | The command's normal output.       |
| `--help`, `help <command>`, `--version`                                                                    | 0         | Help or version text on stdout.    |
| Handler error (any error returned by a command)                                                            | 1         | `Error: <anyhow chain>` on stderr. |
| Clap parse error (unknown subcommand or flag, missing required argument, conflicting flags, invalid value) | 2         | `error: …` plus usage on stderr.   |

There is no per-command exit-code table and no `process::exit` call anywhere in the `id` binary or in `id-cli`: every handler error exits 1, whatever the command. Value-parser failures are clap errors and exit 2; for example `--first 0` fails with `zero is not a valid limit: use at least 1`.

The REPL is the one exception to the handler-error row: inside a REPL session a failed command prints `error: <e>` and the session continues, and the REPL process exits 0 on `quit`, `exit`, `q`, Ctrl+D, or a second Ctrl+C. REPL startup failures (for example an invalid node ID) are handler errors and exit 1. The separate `id-native-shell` binary has its own hand-coded exit codes and is covered in [id-native-shell](native-shell.md); likewise, `id-tui-shell` exits 2 on CLI argument-parsing errors and 1 on session errors.

Worked example (toy data):

```
$ id get not-there.txt
Error: file not found
$ echo $?
1
$ id put --bogus-flag notes.txt
error: unexpected argument '--bogus-flag' found
$ echo $?
2
```

## Command-family map

The parser defines 52 top-level commands and 270 leaf commands in the non-web profile (the web profile additionally exposes `login serve`) (top-level recounted 2026-12-03 from the clap enums in `crates/id-cli/src/cli/`; the earlier 2026-12-03 recount missed `registry` (#18512), which had landed after the 2026-11-30 baseline it started from; `keyset explain` (#18852, PR #19136) then added one leaf, and `host delete-world` (#18856 slice (ii)) added one more; `login` (#13710, PRs #19356, #19371, #19414, #19435 and #19443) then added one top-level command and five leaves — recounted 2026-12-04; `shell-listing` (#20320) then added one top-level command and three leaves; `setup` (#20411) then added one top-level command, itself a leaf; `moderation` (#21621) then added one top-level command and three leaves, `host migrate-out` and `host abort-migration` (#21627) added two leaves, `world lock` and `world tag` (#21646) added two more, and the top-level `join` ticket entry point (#22017) added one top-level command and one leaf; `share` adds one more top-level command and one leaf — live recount 2026-12-11; `graph` (#24388, with the peer-sync, federated, expression and indexed-namespace slices #24458/#24500/#24532/#24588) then added one top-level command and 24 leaves — live recount 2026-12-13; `world preflight` (#27773/#27836/#27842) added one leaf, and `gallery tombstone`, `gallery tombstones`, and `gallery sync-tombstones` (#28215) added three leaves — recounted from Clap source on 2026-12-19; `graph query-ir` plus `backup`, `restore`, and `instance` (#22035, #22304, #18437) bring the live Clap tree to 50 top-level commands and 237 leaf commands in the non-web profile — live recount 2026-12-22; `atlas search` (#31062) then added one top-level command and one leaf, and the 2026-12-24 live recount also corrects a one-leaf drift in the hand-maintained totals: the tree stood at 51 top-level commands and 239 non-web leaves. By 2026-12-26 the tree had grown to 257 non-web leaves, including the nine graph journal commands and nine graph fork commands; by 2026-12-28 it reached 267 and then added `graph document-merge` (PR #34678) and `graph document-history` (PR #34704), bringing the total to 269 non-web leaves; `nav-export` (#32882, PR #34994) then added one top-level command, itself a leaf, bringing the total to 52 top-level commands and 270 non-web leaves; `cli::tests::test_book_command_counts_match_live_clap` checks the book against that tree and excludes only generated help and the web-only `login serve` leaf. The reference chapters divide them as follows:

| Family                          | Commands                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Chapter                                                                         |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| File storage and retrieval      | `put`, `put-hash`, `send`, `get`, `get-hash`, `cat`, `list`, `migrate-tags`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | [File commands: put, get, find and kin](cli-files.md)                           |
| Search                          | `find`, `search`, `show`, `peek`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | [File commands: put, get, find and kin](cli-files.md)                           |
| Tags                            | `tag set`, `tag del`, `tag list`, `tag search`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | [The tag family](cli-tags.md)                                                   |
| Hosting and publications        | `serve`, `publish`, `unpublish`, `publications`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | [serve and publications](cli-serve.md)                                          |
| Registry lists                  | `registry browse`, `registry search`, `registry detail`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | [Design: the registry endpoint](../design/registry-endpoint.md)                 |
| Worlds (playing)                | `world invite`, `world join`, `world records`, `world mirror`, `world download`, `share`, `join`, and kin                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | [World commands: joining and playing](cli-worlds.md)                            |
| Worlds (administering)          | `world install`, `world compile`, `world caps`, `world doctor`, and kin                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | [World commands: administering and verifying](cli-worlds-admin.md)              |
| Shell listings                  | `shell-listing publish`, `shell-listing inspect`, `shell-listing attest`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | [World commands: administering and verifying](cli-worlds-admin.md)              |
| Gallery, match-audit, walk      | `gallery …`, `match-audit …`, `walk …`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | [Gallery, match-audit and walk](cli-gallery-walk.md)                            |
| Groups, documents, claims, keys | `group …`, `delegate`, `revoke`, `doc …`, `claim …`, `talk …`, `writer-sets …`, `id`, `key …`, `keyset …`, `setup`, `peers`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | [Groups, documents, claims and keys](cli-groups-identity.md)                    |
| Login                           | `login binding`, `login prove`, `login register`, `login unlock`, `login enrol`, `login serve`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | [Groups, documents, claims and keys](cli-groups-identity.md)                    |
| Hosted bridge                   | `hosted heads`, `hosted push`, `hosted pull`, `hosted sync`, `hosted custody`, `hosted export`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | [Groups, documents, claims and keys](cli-groups-identity.md)                    |
| Atlas search                    | `atlas search`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | [Atlas search](#atlas-search)                                                   |
| Host mode                       | `host run`, `host list`, `host propose-archive`, `host start`, `host stop`, `host archive`, `host adopt`, `host restore`, `host pin`, `host wake-mode`, `host disk-limit`, `host jurisdiction`, `host region`, `host key`, `host export`, `host migrate-out`, `host abort-migration`, `host import`, `host drill`, `host drill-all`, `host drill-status`, `host delete-world`, `host snapshots`, `host inspect`, `host migrate …`, `host replica …`, `host lan …`, `host pool …`                                                                                                                                                                                                                                                                                                                                                                                                                                                          | [Host mode and graph navigation](cli-host-nav.md)                               |
| MCP gateway                     | `mcp serve`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | [The MCP bridge](mcp.md)                                                        |
| Graph navigation                | `nav neighbors`, `nav backlinks`, `nav threads`, `nav history`, `nav path`, `nav-export`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | [Host mode and graph navigation](cli-host-nav.md)                               |
| Portable graph collections      | `graph fork start`, `graph fork inspect`, `graph fork compare`, `graph fork create`, `graph fork update`, `graph fork merge`, `graph fork pin`, `graph fork follow`, `graph fork replay`, `graph document-history`, `graph document-fork`, `graph document-merge`, `graph eval`, `graph apply`, `graph snapshot`, `graph show`, `graph node`, `graph add`, `graph ref`, `graph hydrate`, `graph get`, `graph link`, `graph property`, `graph match`, `graph path`, `graph query`, `graph query-ir`, `graph federate`, `graph query-host`, `graph bind`, `graph resolve`, `graph names`, `graph offer`, `graph fetch`, `graph share`, `graph missing`, `graph unpack`, `graph journal status`, `graph journal handover-apply`, `graph journal prune-prefix`, `graph journal pin-add`, `graph journal pin-remove`, `graph journal pin-list`, `graph journal inspect-fork`, `graph journal reconcile-fork`, `graph journal verify-integrity` | [The graph family: portable graph collections](cli-graph.md)                    |
| Petnames                        | `petname list`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | [Groups, documents, claims and keys](cli-groups-identity.md)                    |
| Moderation labels               | `moderation sign`, `moderation inspect`, `moderation resolve`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | [Groups, documents, claims and keys](cli-groups-identity.md)                    |
| Store maintenance               | `compact`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | [Data stores and schemas](data-stores.md)                                       |
| Backup, restore, and instances  | `backup create`, `backup verify`, `backup restore`, `backup push`, `backup pull`, `restore`, `instance list`, `instance policy`, `instance autosave`, `instance replay`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | [Backup, restore, and instance commands](#backup-restore-and-instance-commands) |
| Interactive shell               | `repl` (alias `shell`), bare `id`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | [The interactive REPL](repl.md)                                                 |
| Separate shell binaries         | the separate `id-native-shell` and `id-tui-shell` binaries                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | [id-native-shell](native-shell.md)                                              |

Cross-cutting configuration — `defaults.json`, the full environment variable list, and feature-gated builds — is covered in [Configuration and environment](configuration.md). The on-disk layout behind `--data-dir`, `--groups-log` and `--event-store` is covered in [Data stores and schemas](data-stores.md).

## Atlas search

`id atlas search <words...>` is the operator client of the hosted atlas-search Worker. It POSTs `{query, k}` to `/v1/search` with the gate token (vault `atlas.search-worker-gate-token`, passed as `--token` or `ID_ATLAS_TOKEN`) as a bearer header. `--url` / `ID_ATLAS_URL` points it at another instance (default `https://atlas-search.developing-today.workers.dev`); cleartext HTTP is accepted only for `localhost`, `127.0.0.1`, or `[::1]` (the `id hosted` rule), so the token never travels in the clear to a remote host. `--limit` sets how many results to ask for (`1..=100`, default `10`); `--no-cache` skips cache reads (the fresh answer still refreshes the cached entry); `--realtime` serves only a provably fresh answer; `--json` prints JSON instead of lines.

The verb states no user: its request type carries no user field at all, so the answer is the unscoped operator one the Worker pins for gate-token callers — the existing unscoped path, unchanged. The per-user Launchpad ceiling lives on the pm-search door's `launchpad:search` route and in the Atlas search path itself (#30921, #31062); nothing here can widen or narrow it. An answer whose status is not `done` is refused, never served as a partial, and Worker refusals surface in the Worker's own `{error: {code, message}}` words. Text output groups results by the session each chunk came from, under an `atlas search "<query>" results=<N> ceiling=<CEILING>` header; with `--json` the verb prints one object carrying the query, the effective ceiling and corpora, and the groups with full chunk texts.

## Backup, restore, and instance commands

Whole-node `IDBUNDLE/2` backup/restore (`id backup`, `id restore`) and game/utility instance persistence (`id instance`) subcommands are defined in `crates/id-cli/src/cli/backup.rs`.

### `backup create`

Creates a consistent online whole-node `IDBUNDLE/2` backup archive.

```
id backup create -o <OUTPUT> [OPTIONS]
```

| Flag             | Argument  | Default      | Meaning                                                       |
| ---------------- | --------- | ------------ | ------------------------------------------------------------- |
| `-o`, `--output` | file path | required     | Output archive path (for example `./node-backup.idb2`).       |
| `--data-dir`     | dir path  | `.`          | Node data root directory to back up.                          |
| `--node-id`      | string    | `local-node` | Logical node identifier recorded in `manifest.json`.          |
| `--backup-id`    | string    | — (auto)     | Optional explicit backup identifier.                          |
| `--bagit-dir`    | dir path  | — (none)     | Optional directory in which to emit a `BagIt` v1.0 companion. |
| `--json`         | flag      | off          | Emit machine-readable JSON output.                            |

### `backup verify`

Stream-verifies an `IDBUNDLE/2` backup archive (and optional `BagIt` v1.0 companion).

```
id backup verify <ARCHIVE> [--bagit-dir <DIR>] [--json]
```

| Argument / Flag | Kind            | Default  | Meaning                                                                    |
| --------------- | --------------- | -------- | -------------------------------------------------------------------------- |
| `<ARCHIVE>`     | positional path | required | Path to the `.idb2` archive to verify.                                     |
| `--bagit-dir`   | dir path        | — (none) | Optional `BagIt` v1.0 companion directory to verify alongside the archive. |
| `--json`        | flag            | off      | Emit machine-readable JSON output.                                         |

### `backup restore` and `restore`

Atomically verifies and restores an `IDBUNDLE/2` archive into a target directory. Both `id backup restore` and the top-level `id restore` share the same `RestoreArgs` parser.

```
id backup restore <ARCHIVE> --target <DIR> [OPTIONS]
id restore <ARCHIVE> --target <DIR> [OPTIONS]
```

| Argument / Flag     | Kind            | Default  | Meaning                                                                                                                                            |
| ------------------- | --------------- | -------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<ARCHIVE>`         | positional path | required | Path to the `IDBUNDLE/2` archive to restore.                                                                                                       |
| `--target`          | dir path        | required | Target directory to receive the verified restored node data.                                                                                       |
| `--allow-overwrite` | flag            | off      | Allow atomically replacing an existing non-empty target directory.                                                                                 |
| `--no-auto-pin`     | flag            | off      | Receiving host sovereignty: convert imported `PinnedPermanent` instances to `AutoSaved` with an audited transition record instead of auto-pinning. |
| `--bagit-dir`       | dir path        | — (none) | Optional `BagIt` v1.0 companion directory to verify alongside the archive.                                                                         |
| `--dry-run`         | flag            | off      | Verify archive integrity and target preflight checks without creating or modifying `--target`.                                                     |
| `--json`            | flag            | off      | Emit machine-readable JSON output.                                                                                                                 |

### `backup push` and `backup pull`

Pushes a verified local `IDBUNDLE/2` archive to, or pulls and verifies one from, a hosted backup service.

```
id backup push <ARCHIVE> --url <URL> [--token <TOKEN>] [--json]
id backup pull <BACKUP_ID> -o <OUTPUT> --url <URL> [--expected-blake3 <HEX>] [--token <TOKEN>] [--json]
```

| Argument / Flag     | Applies to     | Default  | Meaning                                                              |
| ------------------- | -------------- | -------- | -------------------------------------------------------------------- |
| `<ARCHIVE>`         | `push`         | required | Path to the local `.idb2` archive to push.                           |
| `<BACKUP_ID>`       | `pull`         | required | Remote backup identifier to download.                                |
| `-o`, `--output`    | `pull`         | required | Output archive path.                                                 |
| `--url`             | `push`, `pull` | required | Hosted backup service URL (`https://...`, or loopback `http://...`). |
| `--expected-blake3` | `pull`         | — (none) | Optional expected lowercase 64-hex BLAKE3 digest of the archive.     |
| `--token`           | `push`, `pull` | — (none) | Optional bearer token for authenticated hosted backup endpoints.     |
| `--json`            | `push`, `pull` | off      | Emit machine-readable JSON output.                                   |

### `instance list`, `instance policy`, `instance autosave`, and `instance replay`

Inspects and manages game and utility instance persistence records stored in `.game-persistence.redb`.

```
id instance list [--data-dir <DIR>] [--json]
id instance policy <INSTANCE_ID> [--data-dir <DIR>] [--set <POLICY>] [--reason <TEXT>] [--allow-demotion] [--json]
id instance autosave <INSTANCE_ID> [--data-dir <DIR>] [--latest] [--json]
id instance replay <INSTANCE_ID> [--data-dir <DIR>] [--verify] [--seek-seq <N>] [--seek-tick <T>] [--json]
```

| Argument / Flag    | Applies to                     | Default          | Meaning                                                                 |
| ------------------ | ------------------------------ | ---------------- | ----------------------------------------------------------------------- |
| `<INSTANCE_ID>`    | `policy`, `autosave`, `replay` | required         | Target instance identifier.                                             |
| `--data-dir`       | all `instance` subcommands     | `.`              | Node data directory containing `.game-persistence.redb`.                |
| `--set`            | `policy`                       | — (inspect only) | Transition policy to `ephemeral`, `autosaved`, or `pinned_permanent`.   |
| `--reason`         | `policy`                       | — (none)         | Mandatory non-empty audit reason when transitioning policy.             |
| `--allow-demotion` | `policy`                       | off              | Explicitly authorize a durability demotion (requires `--reason`).       |
| `--latest`         | `autosave`                     | off              | Show only the latest checkpoint and its verified payload size.          |
| `--verify`         | `replay`                       | off              | Verify the full replay tape (header, frames, keyframes, segment roots). |
| `--seek-seq`       | `replay`                       | — (none)         | Plan a deterministic seek to exact frame sequence number `N` (`u64`).   |
| `--seek-tick`      | `replay`                       | — (none)         | Plan a deterministic seek to simulation tick `T` (`u64`).               |
| `--json`           | all `instance` subcommands     | off              | Emit machine-readable JSON output.                                      |

## Companion binary: `id-replay`

`id-replay` (`crates/id-cli/src/bin/id-replay.rs`) is an opt-in public replay replication CLI backed by `id_sync::replay` and Iroh. It operates solely on a dedicated public replica directory (`--store`) and never opens an ID account or private graph.

```text
id-replay --store <DIR> [--pin <HEX>]... [--include-untrusted] [--relay <URL> [--relay-only]] <SUBCOMMAND>
```

| Global flag           | Default         | Meaning                                                                                                                                                   |
| --------------------- | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--store <DIR>`       | required        | Directory dedicated to this public replica.                                                                                                               |
| `--pin <HEX>`         | — (none)        | Trusted Ed25519 issuer in lowercase hex (repeatable for key rotations).                                                                                   |
| `--include-untrusted` | off             | Expose quarantined data (never execute it or use it for scoring).                                                                                         |
| `--relay <URL>`       | — (direct only) | Explicit Iroh relay URL; by default only direct addresses are used.                                                                                       |
| `--relay-only`        | off             | Use only `--relay` with no direct IP or DHT (requires `--relay`; valid only with `serve`, `pull`, or `deposit` without `--listen`, `--addr`, or `--dht`). |

Subcommands:

- `identity --key-file <PATH>` — print the public endpoint ID for a 64-hex Iroh private key without connecting.
- `import --file <PATH> --public` — import a public canonical JSON envelope into `--store` (`--public` required).
- `show --id <ID>` — print one exact local envelope to stdout (diagnostics to stderr).
- `list [--after <ID>]` — enumerate a local page of envelope IDs.
- `fetch --origin <URL> (--id <ID> | --mirror [--cursor <TOKEN>] [--pages <1..=8>])` — explicit HTTPS retrieval with no redirects or fallbacks (`--pages` defaults to `1`).
- `serve --key-file <PATH> [--listen <ADDR>] [--allow-deposit <ENDPOINT_ID>]... [--advertise <SELECTOR>]... [--dht]` — start a public read service (deposits disabled unless `--allow-deposit` is given; `--dht` requires `--advertise` and `--relay`).
- `deposit --peer <ENDPOINT_ID> [--addr <ADDR>] --key-file <PATH> --id <ID> --public` — push one public envelope to a peer (requires `--addr` or `--relay`).
- `find --service <SELECTOR> --id <SHA256_HEX> --dht` — one-shot Mainline DHT lookup through an explicit `--relay` (`--dht` required; needs the `dht` build feature).
- `pull --peer <ENDPOINT_ID> [--addr <ADDR>] (--id <ID> | --mirror [--after <NEXT>])` — fetch one ID or mirror a page from a peer (requires `--addr` or `--relay`).

## Canonical living specifications and CI

- **Plaza ABI v1 (`roc-world`):** [`ABI.md`](../../examples/roc-world/ABI.md) defines `16` `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and `8` `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`host.zig`](../../examples/roc-world/host/src/host.zig) and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** [`ABI.md`](../../examples/roc-web-wasm/ABI.md) defines `14` `web_*` exports (`12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same `8` `roc_*` guest callbacks, verified in [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** [`platform.roc`](../../examples/roc-stdio/platform.roc) defines the `3`-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) specify guest `roc_wants` declarations, ceilings, and refusal semantics.
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
