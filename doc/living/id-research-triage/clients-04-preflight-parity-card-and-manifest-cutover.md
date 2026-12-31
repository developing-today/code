# Research-Inventory Triage -- Clients & Shells Part 4: Pre-Flight Parity Card UX, CLI Preflight, and Manifest Cutover

- **Snapshot commit**: `387f94106af4a7fecfc58a5b54d95f7802ff4b90`
- **Generated (UTC)**: `2026-12-29T02:29:00Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Continuation note**: Published under `20788-b11` (`offset-producer-seat`) following `#20793` exhaustion (`FOCUS-EXHAUSTED.md`).
- **Scope**: 1 previously untriaged `clients-and-shells` entry from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0683`).
- **Dedupe evidence**: Checked open GitHub issues via `repo:developing-today/code is:issue is:open IDEA-0683 OR "Parity Card" OR "world preflight"`. Found direct umbrella tracker `#27653` plus overlapping open issues `#23081`, `#21464`, and `#21467`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (2026-12-30, verified at `93629170ec`)**: Leg 2 of `IDEA-0683` (the standalone read-only `id world preflight` CLI subcommand) has landed since the `2026-12-29` (`387f94106a`) snapshot:
>
> - **Landed (`id world preflight`)**: `WorldCommand::Preflight` (`--manifest`, `--expect-manifest-digest`, `--json`) is wired at `pkgs/id/crates/id-cli/src/cli/world.rs:1342-1353`, backed by `inspect_manifest` in `pkgs/id/crates/id-cli/src/commands/world/preflight.rs` (71 lines) using `id_caps::session_synth::{BuiltinSurface, MAX_PREFLIGHT_MANIFEST_BYTES, WorldPreflightManifest, cli_terminal_platform_declaration, default_surface_identity}`.
> - **Still open**: Browser shell Parity Card UX wiring, migrating `pkgs/id/examples/tutorials/notes-wall/app.toml` (23 lines, no inline `[specializations]` section yet) off its sidecar `pkgs/id/examples/tutorials/notes-wall/specializations.toml` (27 lines), and backfilling `IDEA-0683` in `pkgs/id/book/research/idea-inventory.toml` (still `status = "recorded"` with no `issues` link).

## 1. Entry Accounting Table (1 Entry)

| Entry ID    | Tier | Disposition                                                                                      | Target Packet / Existing Issue / Reason                                                                                                                                                                                                                                                                               |
| ----------- | ---- | ------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0683` | 3    | **Deduped -> `#27653` (secondary `#23081`, `#21464`, `#21467`); backfill `idea-inventory.toml`** | Umbrella issue `#27653` already tracks `IDEA-0683..IDEA-0687` including browser Parity Card UX, `id world preflight`, and `notes-wall` inline `app.toml` cutover; `#23081` also covers symmetric client pre-flight and Parity Card UX. `idea-inventory.toml` still lists `status = "recorded"` with no `issues` link. |

## 2. Dedupe & Link-Backfill Record

### Entry `IDEA-0683`: Browser pre-flight Parity Card UX, standalone `id world preflight` CLI, and `notes-wall` inline `app.toml` cutover

- **Surviving GitHub issues (do NOT file duplicate)**:
  - Primary umbrella: `#27653` (_feat(id): implement Pass 4 reflection roadmap (IDEA-0683..IDEA-0687): Parity Card UX, live WorldHub LeaseMap/DRF, blob GC scheduler, handover gossip, and offline IDBUNDLE/2 verifier_)
  - Overlapping open issues: `#23081` (_symmetric client pre-flight evaluation, four-transport preflight Query API, and Parity Card UX_), `#21464` (_honest platform specialization declarations and 4-transport pre-connect API_), `#21467` (_Platform Conformance Test Kit_)
- **Recommended `pkgs/id/book/research/idea-inventory.toml` backfill**:
  - Update `IDEA-0683` from `status = "recorded"` (no `issues`) to `status = "open-issue"` and `issues = [27653, 23081]`.
- **Grounded source pointers**:
  - `pkgs/id/book/research/research-reflection-memo.md`
  - `pkgs/id/crates/id-web/src/default_home_routes/caps_preflight/handlers.rs`
  - `pkgs/id/crates/id-cli/src/app_manifest.rs`
  - `pkgs/id/examples/tutorials/notes-wall/specializations.toml`
- **Dependencies**: `IDEA-0536`, `IDEA-0579`, `IDEA-0651`, `IDEA-0652`, `IDEA-0653`.
- **Child decomposition sketch (only if `#27653` is split into standalone PRs)**:
  1. Wire browser shell UI to render pre-connect Parity Cards, consent diffs, and per-slot purity badges from `GET /.well-known/id/world/{world_id}/preflight` and `POST /api/caps/*`.
  2. Add the standalone read-only `id world preflight` CLI subcommand in `id-cli`.
  3. Migrate `pkgs/id/examples/tutorials/notes-wall` from sidecar `specializations.toml` to inline `app.toml` `[specializations]` with scoped `fs.sandbox.write` export.

## Fleet Schedule Registry & CI Cross-Reference

Recurring documentation, drift, and verification cadences governing this repository are tracked in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (verified at `2c0addfd2f2a`: `Surface 9` OpenClaw gateway fleet trials L982–L998 and `Surface 4` GitHub Actions schedules 95/95 exact match).

Relevant scheduled workflows:

- [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`)
- [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *`, `workflow_dispatch`)
- [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, cron `17 7 * * *`, `workflow_dispatch`)
- [`code-book-docs.yml`](../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, cron `17 7 * * *`, `workflow_dispatch`)
