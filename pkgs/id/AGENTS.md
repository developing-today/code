# Agent Instructions for `id` Codebase

Guidelines for AI coding agents working on the `id` peer-to-peer file sharing CLI built with Rust and Iroh.

**Updating this file:** Keep prose tight and context-efficient. Prefer links to files over inline examples. Include only essential code samples.

## Critical: Preserving Unstaged Work

**NEVER use `git restore`, `git checkout -- <file>`, or any command that overwrites pre-existing unstaged changes.**

Only discard unstaged work if:

1. The user explicitly instructs you to discard it, OR
2. You ask and receive specific approval to do so

This applies to all files with uncommitted modifications—assume the user has intentional work in progress.

## Critical: Toolchain Files

**NEVER delete `rust-toolchain.toml`** - it is required for Nix builds. The flake.nix uses rust-overlay which reads this file. Deleting it breaks `nix develop` and `nix build`.

## Critical: Nix and Justfile Synchronization

**When adding or modifying justfile commands, ALWAYS add a corresponding `nix run .#<command>` app in `flake.nix`.**

This enables running commands without entering a dev shell (`nix run .#ci`), CI/CD pipelines with pure Nix evaluation, and reproducible execution across systems.

When adding a new just command:

1. Add the recipe to `justfile`
2. Add corresponding app in `flake.nix` `apps` section
3. For CI-verifiable commands, add a check in `flake.nix` `checks` section

**Package management:** Add new dev dependencies to `nix-common.nix` only (never directly to shell.nix or flake.nix). See `nix-common.nix` for the shared package architecture.

## OpenCode Plan Mode

When creating plans for this project:

1. **Write plans to `.opencode/plans/`** in the repo root (create directory if needed)
2. **After finalizing a plan**, add a first task to create a comprehensive docs file following the datetime documentation protocol in "Documenting Design & Architecture Decisions":
   - Create folder: `docs/<UTC_RFC_DATETIME>_<kind>_<name>/`
   - Create document explaining features, design, intent, and architecture in technical detail
   - Limit raw code listings; prefer explanations and file references
   - Near the top, add a relative markdown link to the source plan file (e.g., a `[original plan]` link pointing to `../../.opencode/plans/<plan-file>.md`)
   - Add a "References" section at the bottom that also links to the plan file
3. Plans in `.opencode/plans/` are working drafts; docs files are the comprehensive historical record

**Compaction priority:** During context compaction, active `docs/` and `.opencode/plans/` files should be kept near the top of context. If these files seem no longer relevant, ask the user before removing them from context or starting work without them.

## Environment Setup

Use the Nix dev shell for correct tool versions:

```bash
nix develop   # Preferred: flake-based
nix-shell     # Alternative: legacy
```

Includes: Rust (see `rust-toolchain.toml`), clippy, rustfmt, cargo-llvm-cov, cargo-audit, cargo-outdated, cargo-machete, just. Ignore Nix warnings about disk space or symlinks.

## Build Variants

The project has two build variants:

- **lib** - Rust CLI only (no web dependencies)
- **web** - Rust CLI with embedded web UI (requires Bun)

**Naming convention:** Simple command names default to web variant; use `-lib` suffix for library-only.

```bash
just build          # Build with web UI [requires bun]
just build-lib      # Build library only (no web)
just serve          # Serve with web UI [requires bun]
just serve-lib      # Serve without web UI
just release        # Release build with web UI [requires bun]
just release-lib    # Release build library only
```

**For non-just users (direct cargo/nix):**

```bash
# Library variant (no web, no ssh) - matches root default features (`sandbox-exec`, `world-state`)
cargo build                                                  # Debug build
cargo build --release                                        # Release build
nix build .#id-lib                                           # Nix package (or: just build-nix-lib)

# Web variant (`web`, `sandbox-exec`, `ssh`, `world-state` per `composition/variants.toml`) - requires web assets built first
cd web && bun install && bun run build && cd ..              # Build web assets
cargo build --features web,sandbox-exec,ssh,world-state      # Debug build with embedded web UI
cargo build --release --features web,sandbox-exec,ssh,world-state  # Release build with embedded web UI
nix build                                                    # Nix package (or: just build-nix)
```

**Build variant tracking:** `scripts/build.sh` tracks the last built variant in `.build-variant` inside `CARGO_TARGET_DIR` (or `target/` when unset) to detect when a rebuild is needed due to a variant change.

## Build, Test, and Lint Commands

See [`justfile`](justfile) for all recipes (`just` with no args lists them).

**Essential commands:**

```bash
just check      # Primary quality check - RUN BEFORE COMPLETING WORK
just ci         # CI-safe read-only checks (no modifications)
just fix        # Auto-fix formatting and lint issues
just serve      # Serve with web UI [requires bun]
just run        # Run CLI with arguments
just test       # All fast tests (Rust + TypeScript unit + typecheck)
just test-unit  # Unit tests only (fast)
just test-e2e   # Playwright E2E (chromium + firefox)
just test-nix   # nix flake check (all checks — runs everything)
```

**Testing architecture:** See [`doc/testing-architecture`](../../doc/2026-03-29T00-00-00Z_reference_testing_architecture/2026-03-29T00-00-00Z_reference_testing_architecture.md) for the complete 6-layer testing reference, browser coverage matrix, environment comparison, and "when to add tests where" decision tree.

Adding or updating dependencies is allowed. Inform the user of each one (name, version, why, and the feature it enables) in the final report, and be prepared to rework the code if they object.

## CLI Commands

Run `id --help` for command list, `id <command> --help` for options. See `crates/id-cli/src/cli/mod.rs` for full definitions.

## Project Structure

```
src/                           # Root facade crate (`id`): main.rs, lib.rs re-exports, fileops.rs, graph/, groups/
crates/                        # 33 workspace crates (e.g., id-cli, id-core, id-caps, id-store, id-store-postgres,
│                              #   id-events, id-groups, id-sync, id-worlds, id-directory, id-web, id-render,
│                              #   id-platform-{html,gopher,gemini}, id-client, id-config, id-grants,
│                              #   id-native-shell, id-hw-shell, id-tui-shell, importers, bridges)
tests/cli_integration.rs       # Integration tests
```

## Code Style

**Imports:** Group by std → external crates (alphabetical) → internal (`crate::`, `super::`), separated by blank lines.

**Naming:** Functions `snake_case` (commands prefixed `cmd_`), types `PascalCase`, constants `SCREAMING_SNAKE_CASE`, tests `test_` prefix.

**Error handling:** Use `anyhow::Result<T>`, `bail!()` for early returns, `?` with `.context()` for propagation.

**Lint rules (see `Cargo.toml`):** Denied: `unwrap_used`, `expect_used`, `panic`, `unimplemented`, `todo`, `dbg_macro`. Test modules: add `#[allow(clippy::unwrap_used, clippy::expect_used)]`.

**Tests:** Place in `#[cfg(test)] mod tests` at file bottom.

## Adding Features

1. Add docstrings (`///` for items, `//!` for modules); declare a new module in its parent (`lib.rs`, `mod.rs`) in the same change — an undeclared file is not in the crate, and `bash .github/scripts/check-rust-module-reach.sh` fails on it
2. Add unit tests in `#[cfg(test)] mod tests`
3. Add integration tests in `tests/cli_integration.rs` for CLI behavior
4. Run `just check` before completing
5. For a new Roc module in `packages/<pkg>/`, add it to that package's `package [...]` header in the same change, import it with at least one expect in `tests/Consumer.roc`, and list it in `packages/README.md`. Nothing compiles an unexported module, and `python3 scripts/roc_package_modules.py` fails on it. Write current Roc: `or`, `and` and `!` (not `||`, `&&` or `not`), `Bool.True`/`Bool.False`, and `List.fold` (not `List.walk`). Declare a record as a plain alias (`State : { ... }`) when its values are compared with `==`. Don't name a module after a builtin type such as `Range`. Import id-foundation's `Ascii`, `JsonString` and `Sat` instead of copying byte, JSON-string or saturating helpers (see "One module per concept" in `packages/README.md`)

When tests fail: ensure failure relates to your change, make tests _correct_ not just passing, update tests if behavior changed intentionally.

## Documenting Design & Architecture Decisions

For significant changes, **document first, then implement**. See [`doc/DOCUMENTATION_PROTOCOL.md`](../../doc/DOCUMENTATION_PROTOCOL.md) for the full protocol.

**When to create docs** (load the protocol if any apply):

- New features affecting system behavior or adding new commands
- Architectural changes or major refactors
- Design decisions with non-obvious trade-offs
- Interface or API changes to existing components

**Quick reference:** Create `docs/<UTC_RFC_DATETIME>_<kind>_<name>/` folder with matching `.md` file before implementing.

## Key Patterns

**Command flow:** parse args → check local/remote → open store/connect → execute → cleanup

**Remote operations:** Check if first argument is a 64-char hex node ID to determine local vs remote mode.

**Type definitions:** Define options structs for commands with multiple parameters.

## Workspace & Scheduled CI Governance

- **Cargo workspace (`Cargo.toml`)**: [`Cargo.toml`](Cargo.toml) declares **38** workspace members (root `.`, 33 `crates/*`, and 4 non-default `examples/flock-*` crates), with **26** in `default-members`.
- **Scheduled CI workflows**: Recurring UTC cron workflows (plus `workflow_dispatch`) are tracked in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md), including [`.github/workflows/id-check.yml`](../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC`) and [`.github/workflows/id-roc-game.yml`](../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC`).
- **Patch-series exchange**: Flat `r3` patch-series handoff follows [`doc/living/patch-series-exchange.md`](../../doc/living/patch-series-exchange.md).

## Shared Cargo check artifacts

The id workflow warms `packages.<system>.check-cargo-artifacts` before the
matrix. Crane builds locked all-feature dependencies with dev/test profiles,
incremental compilation disabled and line-table debug info. Keep those settings
aligned with consumers so Cargo can reuse the extracted dependencies.
Standalone `mkCheckWith` checks with `useSharedCargoArtifacts` set inherit
`target.tar.zst` into Cargo’s target directory during postPatch. Supply the
Crane hook, zstd executable and GNU tar together in that conditional native
input list. Keep release and other opt-outs independent of this cache.

From pkgs/id run `python3 scripts/test_shared_cargo_artifacts.py` for the
wiring guard. On a sandboxed Linux builder with sources prefetched, run
`nix build --offline -L .#check-cargo-artifacts` then
`nix build --offline -L .#checks.x86_64-linux.test-unit` on x86_64.
Check the consumer log for extraction from the producer and verbose Cargo
output for fresh dependencies before claiming reuse.
