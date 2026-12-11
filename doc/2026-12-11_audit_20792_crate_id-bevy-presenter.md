# Behavioural Drift Audit: `id-bevy-presenter`

- **Story**: `developing-today/code#20792` (ID docs-versus-code drift audit)
- **Parent / Epic**: `developing-today/code#18437`, `developing-today/code#20785`
- **Audited commit**: `997aca18c49d0f431ba9bc88b1196b500a976a02`
- **Crate scope**: `pkgs/id/crates/id-bevy-presenter/src/{lib,provider,journal_store,remote,world_host,host}.rs`
- **Summary**: **7 holds**, **1 drifted**, **1 unverifiable**

## Evidence Table

| # | Behavioural Claim | Doc Location | Code Location | Verdict | Evidence / Notes |
|---|---|---|---|---|---|
| 1 | `SurfaceGrants::from_ledger` is the only way a surface is enabled, and it reads nothing but the ledger. | `pkgs/id/crates/id-bevy-presenter/src/provider.rs:21-23` | `pkgs/id/crates/id-bevy-presenter/src/provider.rs:126-130` | `drifted` | **Doc says** `SurfaceGrants::from_ledger` is the only way a surface is enabled; **code** exposes a public (non-`#[cfg(test)]`) `pub fn all() -> Self` at `provider.rs:126-130` that enables all three surfaces without consulting a `CapLedger`. |
| 2 | Surface-to-provider mapping binds `Render -> "Screen"`, `Input -> "Key"`, and `AudioOut -> "speech.synthesize"`. | `pkgs/id/crates/id-bevy-presenter/src/provider.rs:13-17` | `pkgs/id/crates/id-bevy-presenter/src/provider.rs:47-53` | `holds` | `Surface::provider_name()` returns the exact three strings documented (`47-53`). |
| 3 | `from_granted_names` rejects unknown provider names via `validate_grant_names` and delegates to `from_ledger`. | `pkgs/id/crates/id-bevy-presenter/src/provider.rs:114-121` | `pkgs/id/crates/id-bevy-presenter/src/provider.rs:114-121` | `holds` | `from_granted_names()` calls `validate_grant_names` first and constructs the grants via `from_ledger`. |
| 4 | `append` writes a full line and syncs via `sync_data()`, rolling back unsynced bytes on failure, while `write()` performs an explicit unsynced group-commit write kept out of `durable_batches` until `mark_synced`. | `pkgs/id/crates/id-bevy-presenter/src/journal_store.rs:4-7` | `pkgs/id/crates/id-bevy-presenter/src/journal_store.rs:250-254, 273-290` | `holds` | `append()` syncs via `sync_data()` and truncates back on error (`250-254`); `write()` buffers without advancing `durable_batches` until `mark_synced` (`273-290`). |
| 5 | `open()` truncates an incomplete trailing line via `set_len` + `sync_all` and rejects corrupt or out-of-order lines. | `pkgs/id/crates/id-bevy-presenter/src/journal_store.rs:9-14` | `pkgs/id/crates/id-bevy-presenter/src/journal_store.rs:192-193` | `holds` | Recovery truncates partial tail bytes with `set_len` and `sync_all` (`192-193`) while rejecting malformed or non-monotonic records. |
| 6 | Remote batch reads cap responses at `MAX_BATCHES_PER_READ = 1024`. | `pkgs/id/crates/id-bevy-presenter/src/remote.rs:30-31` | `pkgs/id/crates/id-bevy-presenter/src/remote.rs:30-31, 315` | `holds` | `MAX_BATCHES_PER_READ = 1024` (`30-31`) is enforced in `answer()` via `max.min(MAX_BATCHES_PER_READ)` (`315`). |
| 7 | `WorldHost` defaults to `DEFAULT_CAPACITY = 8`, and `close()` stops appending and admitting with `WORLD_CLOSED = "the world is closed"`. | `pkgs/id/crates/id-bevy-presenter/src/world_host.rs:10-13, 35-39` | `pkgs/id/crates/id-bevy-presenter/src/world_host.rs:35-39, 257, 353` | `holds` | `WORLD_CLOSED` and `DEFAULT_CAPACITY` match (`35-39`), and both append (`257`) and admission (`353`) reject with `WORLD_CLOSED` once closed. |
| 8 | `ArenaHost` enforces `ARENA_HALF_EXTENT = 3.0` with `OUTSIDE_ARENA = "outside the arena"`, and `ArenaHost::demo` loads genesis positions. | `pkgs/id/crates/id-bevy-presenter/src/host.rs:4-7, 19-22` | `pkgs/id/crates/id-bevy-presenter/src/host.rs:19-22, 35-45` | `holds` | Constants match (`19-22`) and `ArenaHost::demo` seeds the genesis positions (`35-45`). |
| 9 | End-to-end `script` mode and multi-process TCP tests pass against live presenter/host processes. | `pkgs/id/crates/id-bevy-presenter/src/lib.rs:23-25` | Runtime integration tests (outside static doc audit) | `unverifiable` | Requires runtime execution (`cargo test`) not run in this doc-only producer environment. |

## Actionable Drift Summary

1. **`id-bevy-presenter/src/provider.rs:21-23` vs `126-130`**: Either gate `SurfaceGrants::all()` behind `#[cfg(test)]` (or a dedicated test/dev feature) so `from_ledger` is truly the only production path, or update the module doc at `provider.rs:21-23` to document `SurfaceGrants::all()` as an explicit bypass helper.
