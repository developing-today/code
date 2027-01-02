# Release and rollout

Source: `pkgs/id/flake.nix` (the `packages` set), `.github/workflows/id-check.yml`, `.github/workflows/id-hosted-worker-deploy.yml`, `pkgs/id/hosted-worker/wrangler.deploy.toml`, `pkgs/id/hosted-worker/wrangler.toml` and `pkgs/id/hosted-worker/README.md` in https://github.com/developing-today/code/blob/main/pkgs/id/flake.nix — provenance only; this chapter is complete without following it.

The `id` server binary has no tag-and-publish release process of its own. Native shell snapshots do have a manual workflow: it gates, builds, and uploads one app/platform artifact without tagging or publishing. The ordinary Nix package set is built from `main` and verified by the checks that run after each merge. This chapter states what is packaged, how a build reaches a node, and what the hosted edition's rollout status is. The book's own deployment is a separate subject, covered in [Deploying this book](../operations/deploying-this-book.md); this chapter does not repeat it.

## How the `id` binary is packaged

The server packages and native shell executables live in the `packages` set of `pkgs/id/flake.nix`. The server packages are version `0.1.0`; the two native shells are separate outputs so the default `id` package does not acquire their UI dependencies.

| Package           | Executable        | Notes                                                                                                               |
| ----------------- | ----------------- | ------------------------------------------------------------------------------------------------------------------- |
| `id-web`          | `id`              | The primary product and the flake's `default` package. It builds the web assets and Roc platform Wasm host.         |
| `id-lib`          | `id`              | Library variant with no web UI, Bun, or `ssh`; see [Building and testing](building.md).                             |
| `id-native-shell` | `id-native-shell` | Separate Linux and Apple Silicon macOS (`aarch64-darwin`) Bevy shell package; not part of the default `id` package. |
| `id-tui-shell`    | `id-tui-shell`    | Separate Linux terminal shell package; not part of the default `id` package.                                        |

Build either package from `pkgs/id/`:

```sh
nix build .#id-web
nix build .#id-lib
```

From the repository root, the same packages are reachable through the root flake's sub-flake wiring in `lib/default.nix`, which inherits the sub-flake's packages unchanged. The flake also generates one app per public justfile recipe from `just-recipes.json`; its `default` app runs the default package's `bin/id`.

## Shell snapshots

The manual `.github/workflows/id-shell-release.yml` workflow calls `.github/scripts/id-shell-release.sh` for one app/platform pair and uploads a snapshot artifact. Each pair runs its shell-specific gate and the shared shell conformance suite before building and packaging. The current pairs are `id-native-shell/linux-x86_64`, `id-native-shell/macos-aarch64`, `id-tui-shell/linux-x86_64`, `id-web-shell/web` (the `id-web` package that serves the browser shell), and `id-android-shell/android`. The workflow does not create tags or publish GitHub releases; those stay disabled under `.github/ci-policy.md`.

Both packages run their test phase under the `ci-check` profile, with the `serve_tests` tests skipped — those tests bind and listen on sockets, which the Nix sandbox forbids — and with a CA bundle file supplied for the check phase through `SSL_CERT_FILE`.

## Verification on `main`

Merges land on `main` first and are verified there. The workflow `.github/workflows/id-check.yml` (workflow name `id`) is the gate. It runs on its nightly schedule (`41 8 * * *` UTC) and on manual `workflow_dispatch`; the repository's CI policy (`.github/ci-policy.md`) has no push or pull-request triggers. Fleet-wide CI schedules are inventoried in `doc/fleet-schedule-registry.md` (Surface 4).

- A guard job checks the fast-check list in `.github/scripts/id-pr-checks.txt` against the flake first: a new flake check that is neither listed nor explicitly excluded fails the guard by name.
- The workflow also runs the guard, the native arm64 snapshot determinism test (on scheduled runs and full dispatches), the no-world build, a fast preflight, `warmup-cargo-deps` (pre-building shared Crane `cargoArtifacts`), and parallel execution over all 47 checks in `.github/scripts/id-pr-checks.txt` (`lint-and-static` batching 18 fast lint, static, and web checks plus `check-matrix` running 23 parallel checks while deduplicating the 3 identical `crash-gate-{sweep,control,ingest}` aliases into `crash-gate-sampled` and deduplicating `clippy-{native-shell,bevy-bridge,bevy-presenter}` into their paired `test-*` checks, with `full-flake-check` retained as a lightweight aggregator job rather than a monolithic serial `nix flake check ./pkgs/id/`).
- The 8 heavy checks excluded from `.github/scripts/id-pr-checks.txt` (`test-e2e`, `planted-bug-check`, `nixos-serve`, `nixos-world-host`, `nixos-e2e`, `nixos-playwright-e2e-chromium`, `nixos-playwright-e2e-firefox`, `nixos-integration`) run in parallel in `.github/workflows/id-e2e-nightly.yml` after a `warmup` job, nightly (`23 7 * * *` UTC) and on manual `workflow_dispatch`.
- The clean-distro Linux installation oracle runs in `.github/workflows/id-install-oracle.yml` (nightly `41 8 * * *` UTC and manual `workflow_dispatch`, `#23089`), packing `pkgs/id` via `pkgs/id/scripts/linux-install-oracle.sh` and verifying it in stock distribution images with no Nix and no network.

A build that is red on `main` is not a release candidate. There is no second channel — no beta or stable branch — between `main` and a deployed node.

## Rolling a build out to a node

A node is one `id serve` process running one of the two packages against one data directory. Rolling out a new build is: build or fetch the new package, stop the old process, start the new package's `bin/id serve` with the same flags and the same data directory, and confirm the node answers. The operator's view of that work — flags, data directories and health checks — is [Running a node: serve, worlds and the hosted edition](../operations/services.md).

Three format facts bound what a rollout may assume:

- The event store's on-disk format marker is `id.events.store.v9`, and a `v8` store is accepted. A rollout across that boundary does not need a data migration step.
- The tag registry file carries `REGISTRY_VERSION = 1`; the `id-config` document carries `CONFIG_SCHEMA_VERSION = 1`, and a document with any other schema version is rejected, not migrated.
- Guest modules are content-verified, not version-negotiated: a gallery host verifies every bundle file at startup, and a world host loads the module it is given. Rolling out a new guest is installing the new module, per [Add a Roc guest app](add-a-guest.md).

No automatic update mechanism exists in the binary: `id` does not check for, download or apply a newer build of itself. Every rollout is an operator action.

## The hosted edition: deployment workflow and entitlement limits

`pkgs/id/hosted-worker/` separates its local test config from its declarative production deployment (#27686):

- **Production rollout (`.github/workflows/id-hosted-worker-deploy.yml` + `pkgs/id/hosted-worker/wrangler.deploy.toml`):** pushes to `main` touching `pkgs/id/hosted-worker/**` or the workflow (and manual `workflow_dispatch`) run `npm test`, deploy `id-hosted-worker` via `wrangler@4 deploy -c wrangler.deploy.toml` when Cloudflare credentials are configured, and smoke-check fail-closed endpoints at `https://id-hosted-worker.developing-today.workers.dev` (`/v1/objects/smoke` expecting `503 front_door_auth_unconfigured` or `401`, and `/v1/internal/migrations/status` expecting `503 migration_operator_disabled`).
- **Entitlement-blocked omissions:** `wrangler.deploy.toml` binds the provisioned US/EU R2 buckets (`BLOBS_US`, `WORLD_BLOBS_US`, `BLOBS_EU`, `WORLD_BLOBS_EU`), D1 `TENANCY_DB` (`id-hosted-tenancy`), Durable Objects (`UserDO`, `TenantOpsDO`, `PublicPlaneDO`, and `BlobHolderDO` via `BLOB_HOLDERS` migration `v4`, #29557), `[vars]` `REGISTRY_CACHE_TTL_MS = "30000"` (#29625), and both Surface 7 cron triggers (`23 */6 * * *` for the six-hourly publication GC sweep plus holder/meter steps, and `41 * * * *` for hourly `BlobHolderDO` backfill/dry sweeps and metering rollup #23109, #29562, #29651), while intentionally omitting `TENANT_WORKERS` (Workers for Platforms, HTTP 403 code 10121) and `BLOBS_FEDRAMP` / `WORLD_BLOBS_FEDRAMP` (R2 fedramp jurisdiction, HTTP 403 code 10003). `src/routing.ts` fails closed when those bindings are absent.
- **Local dev and test scaffold (`pkgs/id/hosted-worker/wrangler.toml` + `.github/workflows/id-hosted-worker-tests.yml`):** `wrangler.toml` keeps all three jurisdiction R2 bindings (`us`/`eu`/`fedramp`) required by `test/routing.test.ts`. Run locally under `wrangler dev`, local workerd does not implement jurisdiction restrictions, so the application fails closed with `503` (`jurisdiction_unavailable`) by design.
- **Non-production proofs:** `pkgs/id/worker-poc/` is a completed proof of concept for running one example world in a Worker isolate with journal equality against the native host, and its `d1-journal-poc/` subfolder is a local-only probe with placeholder database IDs; neither is deployed.

Two neighbouring Worker workflows remain separate from the hosted edition: `.github/workflows/id-mail-worker-publish.yml` and `.github/workflows/id-mail-worker-promote.yml` manage the `mail` Worker in `nixos/services/id-mail/worker/`, not `id-hosted-worker`. See [The hosted edition](../concepts/hosted.md) and [Running a node: serve, worlds and the hosted edition](../operations/services.md).

## Pre-release Launchpad Explorer and Android CI

Separate from `pkgs/id/hosted-worker/`, the pre-release Launchpad sandbox in `pkgs/id-explorer/` deploys automatically on matching `main` pushes, manual dispatch, and `id-launchpad-v*` releases through `.github/workflows/id-explorer-deploy.yml` (building the `id` container image, staging Roc WASM apps, running Node/Playwright checks, and verifying live deployment drift against `https://id-launchpad.developing-today.workers.dev`). Launchpad Android checks run in `.github/workflows/id-launchpad-android-tests.yml` (nightly `29 7 * * *` UTC and manual `workflow_dispatch`), and unsigned Android release inputs are staged by `id-explorer-deploy.yml` for signing. See [Launchpad web, Android and audio architecture](../plans/launchpad-platform.md) and [Project plans and execution status](../plans/index.md).

## This book's own release

This book ships as the `.#id-docs` Nix build. Its build gate runs on `main` in `.github/workflows/id-docs.yml`, which builds only and never deploys; the actual GitHub Pages deployment is performed by a combined deploy that stages every book in the repository together, because one Pages deployment replaces the whole site. Both halves are specified in [Deploying this book](../operations/deploying-this-book.md), and the maintenance contract that keeps the book true between releases is [Keeping this book current](keeping-this-book-current.md).

## Host ABI & Platform Contract

Guest modules shipped with `id-web`, `id-native-shell`, `id-tui-shell`, and Android shells are content-verified against three living Roc platform contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability declarations (`roc_wants`) follow [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
