# Add a command

Source: `pkgs/id/crates/id-cli/src/cli/mod.rs`, `pkgs/id/crates/id-cli/src/cli/world.rs`, `pkgs/id/crates/id-cli/src/commands/mod.rs`, `pkgs/id/src/main.rs` and `pkgs/id/crates/id-cli/src/repl/runner.rs` in https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-cli/src/cli/mod.rs — provenance only; this chapter is complete without following it.

"Command" here means a new invocable surface on the `id` binary: a top-level command or a subcommand under an existing family. A command is not done when its handler works. It is done when the parser, the handler, the dispatch, the help text, every surface that mirrors it, the tests and this book all describe the same command — in the same change, per [Keeping this book current](keeping-this-book-current.md).

Other workspace binaries — including the separate shell binaries `id-native-shell` (`crates/id-native-shell/src/main.rs`) and `id-tui-shell` (`crates/id-tui-shell/src/main.rs`), as well as `id-bevy-presenter` and `id-import-atproto` — have hand-rolled argument parsers and no clap. This chapter covers the `id` binary only.

## 1. The parser: `crates/id-cli/src/cli/`

The clap derive parser lives in the `id-cli` crate, in `src/cli/`:

| File                                                                       | What it declares                                                                                                                              |
| -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `cli/mod.rs`                                                               | The `Cli` struct with the global flags, the top-level `Command` enum, the `serve` arguments, and the families that have no file of their own. |
| `cli/world.rs`                                                             | The `world` family: one argument struct per subcommand.                                                                                       |
| `cli/graph.rs`                                                             | The `graph` family (`GraphArgs`, `GraphCommand`, and transfer/query argument structs).                                                        |
| `cli/tag.rs`                                                               | The `tag` family.                                                                                                                             |
| `cli/groups.rs`                                                            | The `group` family, plus `delegate` and `revoke`.                                                                                             |
| `cli/host.rs`, `cli/hosted.rs`, `cli/nav.rs`                               | The `host`, `hosted`, and `nav` families.                                                                                                     |
| `cli/login.rs`, `cli/setup.rs`, `cli/mcp.rs`                               | The `login`, `setup`, and `mcp` families.                                                                                                     |
| `cli/gallery.rs`, `cli/registry.rs`, `cli/shell_listing.rs`, `cli/walk.rs` | The `gallery`, `registry`, `shell-listing`, and `walk` families.                                                                              |
| `cli/petname.rs`, `cli/moderation.rs`, `cli/talk.rs`                       | The `petname`, `moderation`, and `talk` families.                                                                                             |
| `cli/claim.rs`, `cli/doc.rs`, `cli/writer_sets.rs`, `cli/match_audit.rs`   | The `claim`, `doc`, `writer-sets` and `match-audit` families.                                                                                 |
| `cli/atlas.rs`                                                             | The `atlas` family (`AtlasTarget`, `AtlasCommand`, and `DEFAULT_ATLAS_URL`, #31062).                                                          |
| `cli/backup.rs`                                                            | The `backup`, `restore`, and `instance` families (`BackupCommand`, `RestoreArgs`, and `InstanceCommand`, #22035 / #22304 / #18437).           |
| `cli/tests.rs`, `cli/world_limits_args_tests.rs`                           | The parser test suites for the `cli` module and world-limits argument validation.                                                             |

Declare the new command in the file for its family: a variant on the family's command enum, an argument struct with one `#[arg]` field per flag or positional, and doc comments on both. The doc comments are the help text — clap renders them — so each one states what the argument does, its literal default where it has one, and any requirement or conflict a caller would otherwise have to read the handler to learn. Follow the family's existing conventions for the repeated shapes:

- World client commands repeat the same connection fields in each argument struct — the node positional, `--admin-token` with env `ID_WORLD_ADMIN_TOKEN`, `--capability` with env `ID_WORLD_CAPABILITY`, `--world` with env `ID_WORLD`, `--addr`, `--no-relay`. They are not global flags. Copy the block from a sibling subcommand; do not invent a new spelling.
- A flag with an environment fallback declares it in the `#[arg(env = "...")]` attribute, with `hide_env_values = true` when the value is a token or capability.
- An optional-value flag declares `num_args = 0..=1` and states its missing-value meaning in its doc comment. The precedent is `--new` on the top-level parser and `--first` / `--last` on the search family.
- A value that must be validated at parse time gets a value parser, so a bad value is a clap error with exit status `2`, not a handler error. The precedent is the result-limit parser shared by `find`, `search`, `show` and `peek`, which rejects `0` with the message `zero is not a valid limit: use at least 1`.

If the new syntax interacts with argument rewriting, check `cli::normalize_args` in `cli/mod.rs`: the top-level entry point rewrites a bare `--new` followed by a subcommand name so the subcommand is not swallowed as the instance name. A new optional-value flag in the leading position needs the same treatment.

### Decide the feature gate before writing the handler

Choose whether a capability should disappear from the parser or remain discoverable with an explicit unavailable response:

| Shape                                               | Precedent                                                                                                                                                                           | Behaviour in a build without the feature                                                                         |
| --------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Parser variant gated with `#[cfg(feature = "...")]` | `login serve` is only present with `web`; use this when the command itself should be absent from a profile.                                                                         | Clap reports an unrecognized subcommand, and the help tree does not show it.                                     |
| Parser unconditional, dispatch gated                | `Command::World` (`world-state`) and `Command::MatchAudit` (`sandbox-exec`): both stay unconditional in the parser, with feature-gated dispatch and fallback arms in `src/main.rs`. | The help tree prints in full, and invocation reports that the missing capability is unavailable.                 |
| Parser unconditional, handler guard                 | `world template-create`, `template-resume`, `program`, `dev`, `measure`, `replay` and `verify` without `sandbox-exec`; also `serve --web` and `serve --server-config`.              | The command parses; the handler refuses execution and names `sandbox-exec` (or `web`) as the rebuild capability. |

The feature names are defined in the root `Cargo.toml` and mirrored in `crates/id-cli/Cargo.toml`; the definitions and defaults are in [Building and testing](building.md). Use `sandbox-exec` for program execution and keep world operations that must remain discoverable in the help tree unconditional with a dispatch fallback.

## 2. The handler: `crates/id-cli/src/commands/`

Handlers live in `crates/id-cli/src/commands/`, one file per family: `put.rs`, `get.rs`, `find.rs`, `list.rs`, `tag.rs`, `backup.rs`, `world.rs` with a `world/` submodule directory, `serve.rs` with a `serve/` submodule directory, `group.rs`, `gallery.rs`, `walk.rs`, and the rest. Add the handler to its family's file, or give a new family its own file, and register the module in `commands/mod.rs`.

Handler rules, from the existing code:

- A handler returns `anyhow::Result<()>`. An error propagated out of `main` prints `Error:` followed by the error chain to stderr and exits with status `1`. There is no per-command exit-code table and no `process::exit` call in the `id` binary or in `id-cli`.
- Multi-target handlers aggregate partial failures into one error instead of failing on the first target. The precedents are `put` and `get`, whose aggregated messages begin `some puts failed:` and `some gets failed:`.
- Empty input is guarded explicitly, with a message that names the missing input. Precedents: `no files provided`, `no sources provided`.
- A handler that operates locally and remotely goes through the family's existing chooser instead of opening the store directly. For file commands that is the meta-client layer in `id-cli` (`MetaClient` in `crates/id-cli/src/meta_client.rs`); the local-serve lock file decides whether operations proxy to a running `serve`.

## 3. The dispatch: `pkgs/id/src/main.rs`

The binary entry point stays in the root package. It imports the parser and the handlers through the facade — `id::{Cli, Command, ...}` — and matches on the parsed `Command`. A new top-level command needs a match arm there. A new subcommand inside an existing family dispatches through that family's handler entry point and needs no change in `main.rs`, unless the family itself is feature-gated at dispatch: the `world` arm uses `world-state` (with legacy alias `world`) and `match-audit` uses `sandbox-exec`, each with one arm compiled when the feature is enabled and one fallback arm compiled without it.

Running `id` with no subcommand starts the REPL. A new command does not change that; a new global flag does interact with it, because the REPL entry is the `None` arm of the same match.

## 4. The REPL: decide explicitly

The interactive REPL does not reuse the clap parser. A line is whitespace-split and matched against literal patterns in `crates/id-cli/src/repl/runner.rs`, with input preprocessing in `crates/id-cli/src/repl/input.rs` and the session state in `crates/id-cli/src/commands/repl.rs` (`ReplContext`). The full REPL surface is [The interactive REPL](../reference/repl.md).

Ask, and record the answer in the change: does this command belong in the REPL too?

- The REPL carries the file-operation set only ([`repl/runner.rs`](../../crates/id-cli/src/repl/runner.rs)): `list`, `put`, `get`, `cat`, `gethash`, `send`, `peers`, `find`, `search`, `show`, `peek`, the `tag` family, `migrate-tags`, and its own session commands. It has no `serve`, `world`, `group`, `doc`, `claim`, `key`, `keyset`, `gallery`, `walk`, `backup`, `restore` or `instance` commands, and a command from those families does not get a REPL form.
- If the command is a file operation and it gets a REPL form: add the match arm in `runner.rs`, add any flag parsing to the hand parser the neighbouring commands use — the REPL re-implements each flag itself, and clap defaults do not carry over — and add the command to the REPL's own `help` output in the same file. Note the standing trap: the REPL's internal default for `find` and `search` format is `union`, where the clap commands default to `tag`. A new shared flag must state its default in both parsers, and the two defaults must be the same unless the difference is deliberate and documented in both places.
- The REPL also has commands with no clap counterpart at all — `delete`, `rename` and `copy` exist only there. A REPL-only command is a legitimate shape for a session operation, but it is a decision, not an accident: the top-level CLI's inability to perform the operation must be stated in the reference chapter.

## 5. Tests

- Parser tests in `crates/id-cli/src/cli/tests.rs`: the new command parses with its defaults, each flag parses in its accepted range, conflicting flags conflict, and any spelling that must stay rejected stays rejected. The precedent for a rejection test is the pair asserting that `serve --replace-defaults` and `peers --replace-defaults` are parse errors.
- Handler tests beside the family's existing tests, and an integration case in `pkgs/id/tests/cli_integration.rs` when the command drives the built binary end to end. The integration harness locates the binary through the `ID_BINARY` environment variable when it is set.
- Run the family first, then the sandbox-safe suite: `cargo nextest run --all-features -p id-cli` for the crate, and `just test-sandbox` for the workspace set. The recipes and their exact commands are in [Building and testing](building.md).
- Every behavioural expectation names its oracle: the recorded output, fixture or invariant the test checks against. A test that only asserts the command exits `0` proves the parser ran, not that the command did the work.

## 6. The book, in the same change

Update the reference chapter that covers the family — the top-level map is [The id command line](../reference/cli.md), and each family has its own chapter in the reference section — plus this chapter if the change alters the pattern it teaches, plus any chapter that states a default the new command changes. A new flag with an environment fallback also updates [Configuration and environment](../reference/configuration.md). The full contract, including the two build gates that enforce the book's own completeness, is [Keeping this book current](keeping-this-book-current.md).

## Canonical living specifications and CI

- **CLI & REPL sources:** [`cli/mod.rs`](../../crates/id-cli/src/cli/mod.rs), [`commands/mod.rs`](../../crates/id-cli/src/commands/mod.rs), [`src/main.rs`](../../src/main.rs), and [`repl/runner.rs`](../../crates/id-cli/src/repl/runner.rs).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) specify guest capability `wants` declarations, ceilings, and provider side-contracts referenced when adding world or capability verbs.
- **Plaza Host ABI v1 (`roc-world`):** [`examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary surfaced through `id world` and `id host` subcommands (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`), and `8` `roc_*` guest callbacks: `roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), implemented in [`examples/roc-world/host/src/host.zig`](../../examples/roc-world/host/src/host.zig) and [`crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`) & native stdio (`roc-stdio`):** [`examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines `14` `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) plus linear `memory`, `web_abi_version() -> 1`, and the same `8` `roc_*` guest callbacks ([`examples/roc-web-wasm/host/src/host.zig`](../../examples/roc-web-wasm/host/src/host.zig)); [`examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) binds `3` pure callbacks (`roc_init`, `roc_update`, `roc_view`), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
