# ID Docs Drift Audit — Slice 29: Research Part 9 (Transports, Routing, Roc, Scale)

- **Snapshot commit**: `a3765c349b85d54fb153685b4c16ece12f02a649`
- **Generated (UTC)**: `2026-12-10T05:20:18Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-transports.md`, `pkgs/id/book/research/roadmap-routing.md`, `pkgs/id/book/research/roc.md`, `pkgs/id/book/research/scale.md`
- **Total checkable behavioural/structural claims extracted**: 4
- **Verdicts**: `3` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                      | Claim summary                                                                                                                                 | Code `file:line` (symbol)                                                                              | Verdict          | Disposition / Notes                                                                                                                    |
| -------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `RS9-01` | `pkgs/id/book/research/research-transports.md:13,29` | `crates/id-transport-nats` landed (#19457) and `crates/id-worlds/src/world_session/mod.rs` defines the transport-neutral world session driver | `pkgs/id/crates/id-transport-nats/Cargo.toml:1; `pkgs/id/crates/id-worlds/src/world_session/mod.rs:1`` | **holds**        | Exact match: both `id-transport-nats` and `world_session/mod.rs` exist in the workspace.                                               |
| `RS9-02` | `pkgs/id/book/research/roadmap-routing.md:44`        | Records SHA-256 provenance of the historical issue-map JSON snapshot                                                                          | `N/A (historical routing note)`                                                                        | **unverifiable** | Point-in-time routing provenance note; no live code constant asserted.                                                                 |
| `RS9-03` | `pkgs/id/book/research/roc.md:26`                    | Checked-in Roc platform exposes versioned `plaza_*` interface and `roc_*` internal host adapter symbols                                       | `pkgs/id/examples/roc-world/platform.roc:1`                                                            | **holds**        | Verified: `examples/roc-world/platform.roc` ships in tree; provider registry count at L36 is explicitly pinned to an earlier revision. |
| `RS9-04` | `pkgs/id/book/research/scale.md:5,29`                | Historical November 23 benchmark tables (reconciled 2026-11-30) recording 256-member hot-world cap                                            | `pkgs/id/crates/id-worlds/src/world/mod.rs:238 (`participants: 256`)`                                  | **holds**        | Benchmark tables are explicitly marked historical; the 256-participant cap matches `WorldLimits::default()`.                           |

## Re-runnable Verification Method

```bash
test -f pkgs/id/crates/id-transport-nats/Cargo.toml && test -f pkgs/id/crates/id-worlds/src/world_session/mod.rs && echo OK
```

## Notes

- NATS transport crate, transport-neutral world session driver, and Roc platform paths hold cleanly.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `RS9-01` | `pkgs/id/book/research/research-transports.md:13,29` | `crates/id-transport-nats` landed (#19457) and `crates/id-worlds/src/world_session/mod.rs` defines the transport-neutral world session driver | `pkgs/id/crates/id-transport-nats/Cargo.toml:1; `pkgs/id/crates/id-worlds/src/world_session/mod.rs:1`` | **holds** | Exact match: both `id-transport-nats` and `world_session/mod.rs` exist in the workspace. |
  | `RS9-02` | `pkgs/id/book/research/roadmap-routing.md:44` | Records SHA-256 provenance of the historical issue-map JSON snapshot | `N/A (historical routing note)` | **unverifiable** | Point-in-time routing provenance note; no live code constant asserted. |
  | `RS9-03` | `pkgs/id/book/research/roc.md:26` | Checked-in Roc platform exposes versioned `plaza_*` interface and `roc_*` internal host adapter symbols | `pkgs/id/examples/roc-world/platform.roc:1` | **holds** | Verified: `examples/roc-world/platform.roc` ships in tree; provider registry count at L36 is explicitly pinned to an earlier revision. |
  | `RS9-04` | `pkgs/id/book/research/scale.md:5,29` | Historical November 23 benchmark tables (reconciled 2026-11-30) recording 256-member hot-world cap | `pkgs/id/crates/id-worlds/src/world/mod.rs:238 (`participants: 256`)` | **holds** | Benchmark tables are explicitly marked historical; the 256-participant cap matches `WorldLimits::default()`. |
