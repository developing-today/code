# Building and testing

Source: `pkgs/id/justfile`, `pkgs/id/flake.nix`, `pkgs/id/Cargo.toml`, `pkgs/id/rust-toolchain.toml`, `pkgs/id/build.rs` and `pkgs/id/web/package.json` in https://github.com/developing-today/code/blob/main/pkgs/id/justfile — provenance only; this chapter is complete without following it.

All commands in this chapter run from `pkgs/id/` unless a command says otherwise. Every just recipe named here exists in `pkgs/id/justfile`; every Cargo flag and feature name exists in `pkgs/id/Cargo.toml`; every Nix package and check name exists in `pkgs/id/flake.nix`.

## The development shell and the toolchain pin

Enter the development shell from `pkgs/id/`:

```sh
nix develop
```

The sub-flake's `devShells.default` provides the build inputs, the native build inputs and the OpenSSL environment the packages use, so the Cargo, just, Bun and Roc commands below run with the pinned tool versions.

The toolchain pin is `pkgs/id/rust-toolchain.toml`:

- channel: `1.99.1`
- components: `rustfmt`, `clippy`, `rust-analyzer`, `llvm-tools`
- profile: `minimal`

The file is read by rustup directly and by the flake through rust-overlay. Its own header states that deleting it breaks `nix develop` and `nix build`. The pin is not the minimum supported version: the root `Cargo.toml` declares `rust-version = "1.96"`. The pin states what the project builds with; `rust-version` states the oldest compiler the manifest accepts.

## Building with Cargo

```sh
cargo build                        # default features: world-state + sandbox-exec, no web UI
cargo build --features web         # the web variant
cargo build --release              # release profile, default features
cargo build --release --features web
```

The justfile wraps the same builds and tracks which variant was built last, in `target/.build-variant` (debug) and `target/.build-variant-release` (release):

| Recipe                   | What it runs                                                                                                                                                  |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `just build`             | `./scripts/build.sh web debug` — the web variant, debug profile. Alias: `build-web`.                                                                          |
| `just build-lib`         | `./scripts/build.sh lib debug` — the library variant: a plain `cargo build` with default features.                                                            |
| `just release`           | `./scripts/build.sh web release`. Aliases: `build-release`, `build-web-release`.                                                                              |
| `just release-lib`       | `./scripts/build.sh lib release`. Alias: `build-lib-release`.                                                                                                 |
| `just build-web-cargo`   | `cargo build --features "$(./scripts/variant-features.sh web --minus-defaults)"` (resolves `web,ssh` from `composition/variants.toml`). Alias: `build-cargo`. |
| `just build-lib-cargo`   | `cargo build`.                                                                                                                                                |
| `just release-web-cargo` | `cargo build --release --features "$(./scripts/variant-features.sh web --minus-defaults)"` (resolves `web,ssh` from `composition/variants.toml`).             |
| `just release-lib-cargo` | `cargo build --release`.                                                                                                                                      |
| `just clean`             | `cargo clean`.                                                                                                                                                |

The `-force` recipes (`build-web-force`, `build-lib-force`, `release-web-force`, `release-lib-force`) bypass the build script's freshness checks and rebuild the web assets or the binary directly.

## Feature flags

The root crate's `[features]` table in `pkgs/id/Cargo.toml` is the whole feature system. `id-core`, `id-cli` and `id-worlds` mirror the `world-state` / `sandbox-exec` paths in their own manifests.

| Feature                      | Definition in the root crate                                                                                                                                                                                                                                                                                   | Default                |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| `world-state`                | Forwards to `id-core/world-state`, `id-cli/world-state` and `id-worlds/world-state`, and enables optional `dep:num-bigint`. It carries journal, replay, rendering and receipt surfaces without enabling program execution.                                                                                     | On, through `default`. |
| `sandbox-exec`               | Depends on `world-state`; forwards to `id-core/sandbox-exec`, `id-cli/sandbox-exec`, `id-worlds/sandbox-exec` and `id-caps/sandbox`. It enables Wasmtime/native program compilation and execution plus `id match-audit`. Without it, execution commands stay visible and return an explicit unavailable error. | On, through `default`. |
| `world`                      | Compatibility alias for `world-state`; retained for existing downstream feature selections.                                                                                                                                                                                                                    | Off.                   |
| `sandbox`                    | Compatibility alias for `sandbox-exec`; retained for existing downstream feature selections.                                                                                                                                                                                                                   | Off.                   |
| `web`                        | Implies `world-state`; links the optional `id-web` dependency and forwards to `id-core/web` and `id-cli/web`. Without it, `id serve --web` fails at startup with an error naming the missing feature.                                                                                                          | Off.                   |
| `ssh`                        | Implies `world-state`; forwards to `id-worlds/ssh` and `id-cli/ssh`. It is the world-over-SSH server inside `id serve --world-ssh-port`. The flag itself parses in every build.                                                                                                                                | Off.                   |
| `dht`                        | Forwards to `id-sync/dht` and `id-cli/dht`: mainline DHT address lookup and publishing. The `serve --dht` flag parses in every build; the feature controls the lookup code behind it.                                                                                                                          | Off.                   |
| `currency-poc-tb`            | Links the optional TigerBeetle Rust client for the currency proof of concept. No command-line surface.                                                                                                                                                                                                         | Off.                   |
| `currency-registry-postgres` | Forwards to `id-currency-registry/postgres`, enabling the Postgres-backed `PostgresStore` for the currency control-plane registry (#10070). No command-line surface.                                                                                                                                           | Off.                   |
| `postgres-profile`           | Links the optional `dep:id-store-postgres` dependency, explicitly opting in to the V4 Postgres record-store capability profile (#10175). Deployment config selects this feature; ordinary builds omit the profile.                                                                                             | Off.                   |
| `default`                    | `["world-state", "sandbox-exec"]`.                                                                                                                                                                                                                                                                             | —                      |

### The CLI-2 split: `--no-default-features` is not the lib build

`cargo build --no-default-features` and the Nix `id-lib` package are different builds. The package README's Cargo quick-start formerly conflated them — disagreements CLI-2 and DES-10 in the book's research — and now uses plain `cargo build` for the lib variant. The facts, from `Cargo.toml` and `flake.nix`:

- A default build already has no web UI: `web` is opt-in and is not in `default`.
- `cargo build --no-default-features` turns the root `world-state` and `sandbox-exec` features off. `id-worlds` remains an unconditional dependency and currently keeps its own state API compiled internally; the root facade and CLI do not surface that capability unless `world-state` is enabled. The `id world` help tree remains visible, but world commands fail with an explicit world-state-unavailable error. A build with `world-state` alone keeps journal/rendering commands and reports execution commands and `id match-audit` unavailable.
- The Nix `id-lib` package sets `buildNoDefaultFeatures = true` and reads `buildFeatures = variantsConfig.variant.lib.features` from `composition/variants.toml` (`["sandbox-exec", "world-state"]`). The shipped lib build is therefore the default-feature build without `web` and without `ssh` — the same feature set as a plain `cargo build`.

The Nix `id-web` package, the flake's default package, reads `buildFeatures = variantsConfig.variant.web.features` from `composition/variants.toml` (`["web", "sandbox-exec", "ssh", "world-state"]`). Both packages install the same single binary as `bin/id`. See [Release and rollout](release-and-rollout.md).

## Web assets

The web variant embeds the frontend at compile time, so the frontend is built first. The justfile's `web` recipe (alias `web-build`) runs `./scripts/build.sh assets`; `web-assets-force` bypasses the freshness check:

```sh
cd web && bun install && bun run build
```

The `web/package.json` build script is five steps:

| Script           | Command                                                                                                                                |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `build:js`       | `bun build src/main.ts --outdir=dist --minify --sourcemap=external --entry-naming=[name].[hash].js`                                    |
| `build:sw`       | `bun build src/sw.ts --outdir=dist --minify --entry-naming=[name].js`                                                                  |
| `build:css`      | `node_modules/.bin/tailwindcss -i src/input.css -o dist/styles.css --minify`                                                           |
| `build:manifest` | `bun run scripts/build-manifest.ts` — renames the stylesheet to its hashed name and writes the asset manifest the templates consume.   |
| `build:assets`   | `bun run scripts/build-assets.mjs` — copies `src/assets/mark-<color>.png` colorway images into `dist/` for `/assets/mark-<color>.png`. |

Output lands in `web/dist`. The root package's `build.rs` enforces the ordering: with the `web` feature on, a release-profile build fails when `web/dist` is missing or holds nothing but its `.gitkeep` placeholder, and the failure message names the `bun install && bun run build` command above. A non-release build creates the directory when it is absent, so `cargo check` and `cargo test` compile on a clean checkout.

## Presenter focus and companion simulator

From `pkgs/id`, run `cargo run -p id-bevy-presenter -- focus-tour` for the public-only D-pad/arrow focus window, or `cargo run -p id-bevy-presenter -- companion-script XAXD` for the headless companion state oracle (`A` approve, `X` synthetic action, `D` disconnect). Approval lasts five minutes on the local monotonic clock. At expiry actions are denied while the fixed “Community garden schedule” projection remains visible; disconnect hides it. These are synthetic simulator behaviors only, not production authentication, network pairing, or physical-TV verification.

## Testing

Run builds and test suites on Fleet against a pushed branch or SHA. Inspect the
targeted plan locally with `bash .github/scripts/id-smoke-check.sh --print render`;
this does not run Cargo. For a renderer parser or validation change, send the
`render` selector to Fleet as described in the
[Fleet build and test runbook](../../../fleet/doc/agents/remote-build-and-test.md).
The renderer smoke does not exercise a live browser or desktop widget.
For a terminal shell contract change, dispatch the `tui` selector on the
pushed ref. It checks the recorded capability statement against the embedded
statement and shared frame contract, not a running terminal or native GUI.
Use `bash .github/scripts/id-smoke-check.sh --print tui` to inspect the plan.

For changes to Roc package discovery, dispatch the `roc-catalog` selector.
It exercises the developer catalogue CLI against real checked-in packages
and its compatibility fixtures. It does not compile Roc or prove a host can
run an app. Inspect the command with `bash .github/scripts/id-smoke-check.sh
--print roc-catalog`.

For a deterministic simulator smoke check, dispatch the `netsim` selector on
the pushed ref. It runs one named test: adjacent diagnostic windows recover the
same seeded replay as a single window. Print the plan locally with `--print
netsim` without compiling. To include the crashable journal and other network
simulator cases, dispatch the following command from the repository root:

```sh
nix develop --accept-flake-config ./pkgs/id --command bash pkgs/id/examples/id-netsim/verify.sh
```

Neither check sends packets or verifies a real storage or network recovery.

Tests run under cargo-nextest where the justfile uses it. The recipes:

| Recipe                        | What it runs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `just test-rust`              | `cargo nextest run --all-features`, then `cargo test --all-features --doc` for the doc tests nextest does not run. Alias: `test-cargo`.                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `just test`                   | `test-rust` plus `test-web-unit` plus `test-web-typecheck`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `just test-sandbox`           | `cargo nextest run --all-features -E 'not test(serve_tests)'` — the full Rust suite minus the tests that bind and listen on sockets, which the Nix sandbox forbids.                                                                                                                                                                                                                                                                                                                                                                                                     |
| `just test-full`              | `cargo nextest run --all-features --no-fail-fast`, then the `regression_replay` test target, then the `tuple_properties` target with `PROPTEST_CASES` defaulting to `4096` and `ID_TUPLE_FUZZ_CASES` defaulting to `20000`.                                                                                                                                                                                                                                                                                                                                             |
| `just test-unit`              | `cargo nextest run --all-features --lib`. Alias: `test-lib`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `just test-crate-integration` | Five named integration targets in sub-crates the root shards do not cover: `id-caps` `roc_import_policy`, `id-cli` `aliases`, `id-core` `probe_petname_load`, `id-store` `store_traits`, `id-web` `web_router_security`.                                                                                                                                                                                                                                                                                                                                                |
| `just test-native-shell`      | `cargo nextest run -p id-native-shell`. A separate recipe because the crate is not a default member.                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `just test-android-remote`    | `cargo test -p id-android-remote`. A separate recipe because the Android bridge is a non-default workspace member.                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `just test-tui-shell`         | `cargo nextest run -p id-tui-shell`. Same reason; runs the terminal shell capability-statement tests (#12818).                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `just test-hw-shell`          | `cargo nextest run -p id-hw-shell`. Same reason.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `just test-bevy-bridge`       | `cargo nextest run -p id-bevy-bridge`. Same reason. Its replay oracle is the acceptance gate for a bump of the bridge's pinned `bevy_ecs` (#13704).                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `just test-bevy-presenter`    | `cargo nextest run -p id-bevy-presenter`. Same reason. It runs the 2D presenter-client app headless against a demo world hosted in a separate process (#13705), and the host posture, where the Bevy process hosts the world with its journal on disk and admits other presenters (#13706). The synthetic `companion-script` oracle starts read-only, approves one fixed public projection for five minutes of local monotonic time, and denies actions at or after expiry while leaving that projection visible; it makes no production-auth or network-pairing claim. |
| `just test-rust-examples`     | `cargo test` against the standalone Rust guests (`rust-world`, `rust-counter`, `rust-cells`, `rust-orbit`, `rust-colony`, `rust-sketch`) plus the four FLOCK1 solver fixtures (`flock-rapier-replay`, `flock-avian`, `flock-comparison`, `flock-component`) for #22773.                                                                                                                                                                                                                                                                                                 |
| `just test-sketch`            | `cargo nextest run --all-features -p id --test sketch_host_play` — loads `examples/rust-sketch/sketch.wasm` on the regular host and asserts snapshot/restore plus next-operation equivalence (#13656).                                                                                                                                                                                                                                                                                                                                                                  |
| `just test-integration`       | `cargo nextest run --all-features --test cli_integration`. Alias: `test-int`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `just test-web-unit`          | `cd web && bun run test` (Vitest), then the build-manifest shell test.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `just test-web-typecheck`     | `cd web && bun run typecheck` (`tsc --noEmit`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `just roc-test`               | `bash scripts/roc-test.sh` — the Roc library `expect` tests with the pinned Roc compiler.                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `just test-e2e`               | A `build` first, then one Playwright invocation per spec file in `e2e/tests/`, each with a fresh ephemeral server. `test-e2e-chromium` and `test-e2e-firefox` run one browser project each.                                                                                                                                                                                                                                                                                                                                                                             |
| `just crash-gate`             | `cargo test --release --features web --test crash`, skipping the `write_corpus` tests. Four split recipes — `crash-gate-sampled`, `crash-gate-sweep`, `crash-gate-control`, `crash-gate-ingest` — partition the same tests by name filter for the pull-request gate.                                                                                                                                                                                                                                                                                                    |

The App development tutorial has its own end-to-end verifier, outside the recipes above: `bash examples/tutorials/notes-wall/verify.sh` runs `roc test`, builds the app for roc-world, roc-web-wasm and roc-stdio, validates its sidecar `specializations.toml`, and drives the built artifacts on stdio, web Wasm, and a live `id serve` over HTTP, Gemini and telnet. It needs the pinned Roc toolchain, Node, Python 3.11+ and an existing `id` binary (`ID_BIN`, default `target/debug/id`); see [App development: one app on web, terminal, HTTP and Gemini](app-development.md).

Run one test by name with the recipe `test-one`, which takes the test name as its single argument and runs `cargo nextest run --all-features -E 'test(<NAME>)'` with the name substituted. Example with toy data: `just test-one my_test`.

### Checks: just and Nix

| Recipe or command  | What it runs                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `just cargo-check` | `cargo check --all-targets --all-features`.                                                                                                                                                                                                                                                                                                                                                                                              |
| `just clippy-lint` | `cargo clippy --all-targets --all-features`. `clippy-native-shell`, `clippy-bevy-bridge` and `clippy-bevy-presenter` run clippy separately for those non-default workspace members.                                                                                                                                                                                                                                                      |
| `just fmt-check`   | `cargo-fmt-check` (`cargo fmt -- --check`) plus `web-fmt-check` (Biome format over the web and e2e sources).                                                                                                                                                                                                                                                                                                                             |
| `just ci`          | The read-only CI set, in recipe order: `cargo-fmt-check`, `web-fmt-check`, `cargo-check`, `clippy-lint`, `clippy-native-shell`, `clippy-bevy-bridge`, `clippy-bevy-presenter`, `web-lint`, `test-sandbox`, `test-native-shell`, `test-android-remote`, `test-tui-shell`, `test-hw-shell`, `test-bevy-bridge`, `test-bevy-presenter`, `test-rust-examples`, `test-web-unit`, `test-web-typecheck`, `roc-test`, `doc`, `build`, `release`. |
| `just check`       | `fix` first (auto-fix formatting and lints), then `ci`. Alias: `check-all`.                                                                                                                                                                                                                                                                                                                                                              |
| `just doc`         | `cargo doc --no-deps --document-private-items`.                                                                                                                                                                                                                                                                                                                                                                                          |
| `just test-nix`    | `nix flake check` in `pkgs/id`. Aliases: `check-nix`, `nix-check`.                                                                                                                                                                                                                                                                                                                                                                       |

The flake's `checks` set in `pkgs/id/flake.nix` exposes the CI set as individual named checks — among them `cargo-fmt-check`, `clippy-lint`, `clippy-native-shell`, `web-lint`, `test` (which runs the `test-sandbox` recipe), `test-unit`, `test-crate-integration`, `test-native-shell`, `test-android-remote`, `test-hw-shell`, `test-rust-examples`, `test-int`, the four integration shards `test-shard-0` to `test-shard-3`, `roc-test`, `roc-examples`, `doc`, `cargo-check`, `prod-lines-check`, the five `crash-gate` checks and `just-recipes-drift` — plus NixOS VM checks for serve and end-to-end tests on Linux. The `default` check runs the `ci` recipe.

Two counts once circulated for this check set and disagreed — disagreement DES-4 in the book's research: `ARCHITECTURE.md` stated 11 CI checks in its build-system section and 27 checks in its testing section, and the justfile's `test-nix` comments also stated 27. All three were wrong. Measured on 2026-11-23 at `06450991e33`, `checks.x86_64-linux` has 50 attributes, from `nix eval '.#checks.x86_64-linux' --apply 'x: builtins.length (builtins.attrNames x)'` in `pkgs/id`; `ARCHITECTURE.md` now records that measurement and its method, and the justfile no longer states a fixed total.

At the repository level, `.github/workflows/id-check.yml` (workflow name `id`; scheduled `41 8 * * *` UTC + `workflow_dispatch`) runs nightly and on manual dispatch only; the repository's CI policy has no push or pull-request triggers. Each run checks the fast-check list in `.github/scripts/id-pr-checks.txt` against the flake and then runs the full `nix flake check`, which covers every check on that list. The end-to-end browser and NixOS VM checks run in `.github/workflows/id-e2e-nightly.yml` (scheduled `23 7 * * *` UTC + `workflow_dispatch`). Both workflows are cataloged in `doc/fleet-schedule-registry.md`.

### Test counts are dated measurements

This book states no standing test totals (disagreement DES-7: no record names how its count was produced, so the package documents no longer state totals either). A count is a measurement of one run on one date, and it is recorded with its date or not at all. One count was supplied to this book's research from a separate work lane: an `id-sync` nextest run reported as 474 passed, attributed to the lane for issue #13291. That count is unverified here — it was not re-run for this chapter, and no date for the run was supplied with it — so it is recorded as a claim to re-measure, not as a fact about the current tree. To produce a current count for one crate, run `cargo nextest run --all-features -p id-sync` in `pkgs/id/` and record the summary line with the date and the commit.

## Running a node while developing

The serve recipes in the justfile:

| Recipe            | What it runs                                                                                                                                          |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `just serve`      | The web assets, then `cargo run --features web -- serve --web` with any extra arguments appended.                                                     |
| `just serve-lib`  | `cargo run -- serve` with any extra arguments appended — no web UI.                                                                                   |
| `just serve-new`  | A new named instance: `cargo run --features web -- --new=<NAME> serve --web --port 0`. An empty name asks for a random 8-hex-character instance name. |
| `just repl`       | `cargo run -- repl`.                                                                                                                                  |
| `just kill-serve` | Kills any running `id serve` processes, waits, then serves. This is also the justfile's default recipe: bare `just` restarts the server.              |

`id serve` itself defaults to web port `3000` on bind address `127.0.0.1`; the full flag set is in [serve and publications](../reference/cli-serve.md).

On the NixOS host configuration, `nixos/services/id-mail/default.nix` configures the primary `id` instance on port `3005` (`services.id.instances.primary.port = 3005`). A second demo node on loopback port `3210` appears only in operator standing notes and is not configured in the repository. Neither number is a binary default; a stock `id serve --web` with no `--port` flag listens on `3000`.

## Canonical living specifications and CI

- **Plaza ABI v1 (`roc-world`):** [`ABI.md`](../../examples/roc-world/ABI.md) defines `16` `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and `8` `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`host.zig`](../../examples/roc-world/host/src/host.zig) and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** [`ABI.md`](../../examples/roc-web-wasm/ABI.md) defines `14` `web_*` exports (`12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same `8` `roc_*` guest callbacks, verified in [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** [`platform.roc`](../../examples/roc-stdio/platform.roc) defines the `3`-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) specify guest `roc_wants` declarations, ceilings, and refusal semantics.
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
