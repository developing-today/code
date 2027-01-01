# Installation and provisioning

ID builds from the `developing-today/code` repository, in `pkgs/id/`. This
chapter covers the two build routes the package README documents — Nix
with `just`, and Cargo directly — the feature split that decides what a
given build contains, the data directory a node creates, and the version
check that proves the binary you built is the binary you are running.

All commands below run inside `pkgs/id/`.

## Enter the development shell (Nix route)

```bash
# Inside pkgs/id/
nix develop

# Or from the repository root for one-off commands (used by CI and Fleet):
nix develop ./pkgs/id --command cargo build --manifest-path pkgs/id/Cargo.toml
```

The dev shell provides the full tool set the README lists: Rust 1.99.1
(pinned in `pkgs/id/rust-toolchain.toml`; `pkgs/id/Cargo.toml` sets
`rust-version = "1.96"` and `edition = "2024"`),
clippy, rustfmt, cargo-llvm-cov, cargo-audit, cargo-machete, `just`, Bun,
TypeScript, Chromium, and Firefox. The Cargo route below needs only Rust
for the library build, and Rust plus Bun for the web build.

## Build with just

```bash
# Library build (no web UI, no Bun required)
just build-lib

# Full build with the web UI (requires Bun)
just build
```

`just build-lib` runs the `lib` variant of `scripts/build.sh`;
`just build` runs the `web` variant, which builds the TypeScript frontend
in `pkgs/id/web/` first and embeds the result in the binary. The matching
serve recipes in `pkgs/id/justfile` are `just serve-lib` (which runs
`cargo run -- serve`), `just serve` (which builds frontend assets via the
`web` recipe first and then invokes `serve-web`), and `just serve-web`
(which skips asset building and runs
`cargo run --features web -- serve --web`).

The two Nix packages in `pkgs/id/flake.nix` install the same single `id`
binary under two feature sets:

| Nix package                    | Features (from `composition/variants.toml`)                        | Web UI | World SSH serving |
| ------------------------------ | ------------------------------------------------------------------ | ------ | ----------------- |
| `id-web` (the default package) | `web`, `sandbox-exec`, `ssh`, `world-state`                        | yes    | yes               |
| `id-lib`                       | `sandbox-exec`, `world-state` (built with `--no-default-features`) | no     | no                |

Build them with `just build-nix` (the web variant) and
`just build-nix-lib` (which runs `nix build .#id-lib`).

## Build with Cargo

```bash
# Default build: world state and sandbox execution, no web UI
cargo build

# Web UI build: build the frontend assets first, then enable the feature
cd web && bun install && bun run build && cd ..
cargo build --features web
```

The root package's feature table is the authority:

- `default = [world-state, sandbox-exec]`. A plain `cargo build` therefore
  includes durable world state and the Wasmtime/native execution path, and
  excludes the web UI and world SSH serving. Legacy feature aliases `world`
  and `sandbox` remain available for downstream builds.
- `web = [world-state, …]` is a separate opt-in feature (it implies `world-state` in [`pkgs/id/Cargo.toml`](../../Cargo.toml)). It is not part of the default set.
- `ssh = [world-state, …]` adds world serving over SSH.
- `dht` adds mainline DHT address lookup. It is off in the default build.
- `currency-poc-tb` adds the TigerBeetle client for the currency proof of
  concept. It adds no CLI surface.
- `currency-registry-postgres` (`id-currency-registry/postgres`) opts in to
  the durable Postgres adapter for `id-currency-registry`. It is off by
  default so ordinary `id` builds keep Postgres out of their dependency
  graph, and it adds no CLI surface.
- `postgres-profile` (`dep:id-store-postgres`) opts in to the V4 Postgres
  record-store capability profile (#10175). Deployment config selects this
  feature; ordinary builds omit the profile.

### The `--no-default-features` trap (disagreement CLI-2, resolved)

The README's Cargo quick start once presented this command as the
library-only build:

```bash
cargo build --no-default-features
```

The source disagrees with the old framing, and this book follows the source.
Because `default = [world-state, sandbox-exec]`, `--no-default-features`
removes both capabilities and leaves `web` off. The concrete losses in a
`--no-default-features` build are:

- `id match-audit` remains visible but fails with `this build has no
sandbox-exec support`.
- Every other `id world …` command still parses and still prints its full
  `--help` tree, but fails with `this build has no world-state support`.
- A build with `world-state` but without `sandbox-exec` keeps journal
  inspection/backup, state rendering and receipt surfaces. Execution commands such as `world
template-create`, `program`, `dev`, `measure`, `replay` and `verify`
  remain visible and return an explicit execution-unavailable error.
- `id serve --web` fails at startup with an error stating the binary was
  built without the `web` feature.
- `id serve --server-config <FILE>` fails at startup with an error
  stating the binary was built without the `world-state` feature.
- `id serve --world-module <FILE>` fails at startup unless
  `sandbox-exec` is enabled.

What a `--no-default-features` build keeps: the file commands, `tag`,
`group`, `delegate`, `revoke`, `doc`, `claim`, `writer-sets`, `walk`,
`gallery`, `key`, `keyset`, `peers`, and the REPL. `id walk` is not
feature-gated anywhere and works in every build.

The Nix `id-lib` package is the build the old README command intended: it is
built with default features off (`buildNoDefaultFeatures = true`) and enables
the canonical feature list from `composition/variants.toml`
(`buildFeatures = [sandbox-exec, world-state]`).
For the same feature set directly with Cargo, use:

```bash
cargo build --no-default-features --features world-state,sandbox-exec
```

## Provision a data directory

An `id` node keeps all of its state in one data directory. The default
data directory is the current working directory. Two global flags, given
before the subcommand, change it:

- `-d, --data-dir <DIR>` — use `<DIR>` as the base directory. It is
  created if missing. The process changes directory into it at startup.
- `--new [<NAME>]` — create a fresh instance directory at
  `.iroh/<NAME>/` under the current directory and use it. The name is
  optional: a bare `--new` generates a random 8-hex name. The command
  fails if the directory already exists, and the name must not contain
  `/`, `\`, or `..`. `--new` conflicts with `--data-dir`.

Inside the data directory, the layout is:

| Path                 | What it is                                                                                                                                                                                                   |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `.iroh-store/`       | The Iroh blob store (redb plus data files), with the Iroh docs store under `.iroh-store/docs/`. The constant is `STORE_PATH = ".iroh-store"` in `id-store`.                                                  |
| `.iroh-key`          | The node's own key file. The client key file is `.iroh-key-client`.                                                                                                                                          |
| `.iroh-serve.lock`   | The lock file a running `id serve` holds. Its presence is how the REPL and other commands detect the local serve and proxy operations to it. The constant is `SERVE_LOCK = ".iroh-serve.lock"` in `id-core`. |
| `.iroh-meta/`        | The tag-store registry directory; the registry file inside it is `.iroh-meta/registry.json`.                                                                                                                 |
| `.id-worlds/<NAME>/` | Per-world files for a hosted world, where `<NAME>` is the world name (default `lobby`).                                                                                                                      |
| `events/`            | The event store directory used by `doc`, `claim`, and `writer-sets`. This is the runtime default of the global `--event-store <DIR>` flag; a relative value is relative to the data directory.               |
| `groups.jsonl`       | The group log used by `group`, `delegate`, and `revoke`. This is the runtime default of the global `--groups-log <FILE>` flag; a relative value is relative to the data directory.                           |

One disagreement is worth knowing before you go looking for the lock:
the module documentation in `crates/id-cli/src/commands/serve.rs` once
drew the lock file as `.id-serve-lock`. That spelling was wrong
(disagreement CLI-5, resolved — the module documentation now matches).
The constant, the `--data-dir` help text, and the code all use
`.iroh-serve.lock`.

`id serve --ephemeral` skips provisioning entirely: it uses in-memory
stores, and all content is lost when the process exits.

Identity provisioning is separate from the data directory. A node
creates its key on first use of the store. The `id key` and `id keyset`
command families export, import, enrol, and recover keys; passphrases
are always hidden prompts, never flags. Those commands are covered in
[Groups, documents, claims and keys](../reference/cli-groups-identity.md).

## Verify the install

```bash
id --version
```

A correct build prints two lines:

```text
id 0.1.0
defaults: file sha256=<hash> mode=append
```

The first line is the version, `0.1.0`. The second line is the
embedded-defaults provenance, installed by `pkgs/id/src/main.rs`: it
states which defaults source is in force for peer discovery — the
embedded `defaults.json` file (with its SHA-256 and its `mode`, `append`
in the shipped file) or the built-in equivalent. A one-line version
output means the binary in front of you is an older build whose surface
also differs from the source in other ways (disagreement CLI-4): older
Nix store builds accept a `serve --replace-defaults` flag the current
parser rejects, spell the defaults file `defaults.conf`, and have no
`walk` command.

Check which `id` you are running before trusting the output. The name
collides with the GNU coreutils `id` program by design — the platform
even has an `id id` command that prints the node's identity — and a
system `id` on the `PATH` prints user and group IDs instead of the two
lines above. If `id --version` does not print both lines, the binary on
your `PATH` is not the one this chapter built.

## Scheduled CI & Fleet Registry

Automated `pkgs/id` build and check schedules are tracked in the repository's
central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC), plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
- [Wants Protocol](../../crates/id-caps/WANTS_PROTOCOL.md) — capability negotiation and wants protocol.
- [Roc World ABI](../../examples/roc-world/ABI.md) — Roc world host/guest ABI contract.
- Toolchain and variant manifests: [`rust-toolchain.toml`](../../rust-toolchain.toml), [`Cargo.toml`](../../Cargo.toml), and [`composition/variants.toml`](../../composition/variants.toml).

Next: [Quickstart](quickstart.md) runs one complete
store, fetch, tag, and find pass against a fresh data directory.

## Host ABI & Capability Boundary

Installed `id` builds execute guest modules across three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
