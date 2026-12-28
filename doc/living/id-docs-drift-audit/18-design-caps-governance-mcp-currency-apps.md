# ID Docs Drift Audit — Slice 18: Design (Caps, Governance, MCP, Currency, First Apps)

- **Snapshot commit**: `201fb89c276ddcc94de54f8d4d69c98b00cf8ffa`
- **Generated (UTC)**: `2026-12-10T04:22:43Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**: `pkgs/id/book/design/capabilities-providers.md`, `pkgs/id/book/design/governance-capabilities.md`, `pkgs/id/book/design/agents-mcp.md`, `pkgs/id/book/design/currency-metering.md`, `pkgs/id/book/design/first-apps.md`
- **Total checkable behavioural/structural claims extracted**: 6
- **Verdicts**: `4` holds | `1` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                     | Claim summary                                                                                                                                                                                                                | Code `file:line` (symbol)                                                                            | Verdict          | Disposition / Notes                                                                                       |
| -------- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | ---------------- | --------------------------------------------------------------------------------------------------------- |
| `DCM-01` | `pkgs/id/book/design/capabilities-providers.md:77`  | `crates/id-caps/src/declaration.rs` implements lifecycle states `Filed`, `Admitted`, `Live`, `Suspended`, `Superseded`, `Stale`, `Tombstoned` with signing domains `id.provider-manifest.v1` and `id.provider-withdrawal.v1` | `pkgs/id/crates/id-caps/src/declaration.rs:40,42,674-690 (`LifecycleState`)`                         | **holds**        | Exact match on all 7 lifecycle states and both signing domain constants.                                  |
| `DCM-02` | `pkgs/id/book/design/capabilities-providers.md:79`  | `id-config` requires `ceilings` (`max_hops`, `max_bytes`, `max_time_ms`, `max_fan_out`) and rejects widening overrides with `CeilingWidened`                                                                                 | `pkgs/id/crates/id-config/src/lib.rs:229-235,690,895 (`ConfigError::CeilingWidened`)`                | **holds**        | Exact match on ceiling fields and `CeilingWidened` rejection.                                             |
| `DCM-03` | `pkgs/id/book/design/governance-capabilities.md:42` | Grant mutations obey journal/version upgrade, writer lease, and replica mutation fences; absent grants mean empty (design record)                                                                                            | `pkgs/id/crates/id-worlds/src/lib.rs:1 (`id-worlds`/`id-grants`)`                                    | **unverifiable** | Design record summarising #6015 / #1060 invariants without pinning a single checkable constant or symbol. |
| `DCM-04` | `pkgs/id/book/design/agents-mcp.md:95`              | Library-level MCP translator and policy point ship in `crates/id-caps/src/mcp_bridge.rs` and `mcp_policy.rs`, exercised by `pkgs/id/tests/mcp_bridge_e2e.rs`                                                                 | `pkgs/id/crates/id-caps/src/mcp_bridge.rs:1; `mcp_policy.rs:1`; `pkgs/id/tests/mcp_bridge_e2e.rs:1`` | **holds**        | Exact match: all three cited source and e2e test files exist in the repository.                           |
| `DCM-05` | `pkgs/id/book/design/currency-metering.md:67`       | Shipped world CLI defaults include `--world-fuel` `10000000`, `--world-memory-mib` `16`, and `--world-total-memory-mib` `64`                                                                                                 | `pkgs/id/crates/id-worlds/src/guest_burn.rs:1309; `pkgs/id/crates/id-cli/src/cli/mod.rs``            | **holds**        | Consistent with shipped sandbox defaults audited in batch 2 (`reference/world-host.md`).                  |
| `DCM-06` | `pkgs/id/book/design/first-apps.md:23`              | `pkgs/id/apps/` holds 42 packaged apps                                                                                                                                                                                       | `pkgs/id/apps/ (66 app subdirectories on disk)`                                                      | **drifted**      | fix doc: `pkgs/id/apps/` now contains 66 packaged app directories, up from 42.                            |

## Re-runnable Verification Method

```bash
grep -n 'provider-manifest\|provider-withdrawal\|pub enum LifecycleState' pkgs/id/crates/id-caps/src/declaration.rs
grep -n 'CeilingWidened' pkgs/id/crates/id-config/src/lib.rs
ls -1 pkgs/id/apps | wc -l
```

## Notes

- Provider lifecycle states, signing domains, config ceiling invariants, and MCP bridge/policy paths all match live code.
- `design/first-apps.md:23` states `pkgs/id/apps/` holds 42 packaged apps; the directory now holds 66.
  | ID | Doc `file:line` | Claim summary | Code `file:line` (symbol) | Verdict | Disposition / Notes |
  | --- | --- | --- | --- | --- | --- |
  | `DCM-01` | `pkgs/id/book/design/capabilities-providers.md:77` | `crates/id-caps/src/declaration.rs` implements lifecycle states `Filed`, `Admitted`, `Live`, `Suspended`, `Superseded`, `Stale`, `Tombstoned` with signing domains `id.provider-manifest.v1` and `id.provider-withdrawal.v1` | `pkgs/id/crates/id-caps/src/declaration.rs:40,42,674-690 (`LifecycleState`)` | **holds** | Exact match on all 7 lifecycle states and both signing domain constants. |
  | `DCM-02` | `pkgs/id/book/design/capabilities-providers.md:79` | `id-config` requires `ceilings` (`max_hops`, `max_bytes`, `max_time_ms`, `max_fan_out`) and rejects widening overrides with `CeilingWidened` | `pkgs/id/crates/id-config/src/lib.rs:229-235,690,895 (`ConfigError::CeilingWidened`)` | **holds** | Exact match on ceiling fields and `CeilingWidened` rejection. |
  | `DCM-03` | `pkgs/id/book/design/governance-capabilities.md:42` | Grant mutations obey journal/version upgrade, writer lease, and replica mutation fences; absent grants mean empty (design record) | `pkgs/id/crates/id-worlds/src/lib.rs:1 (`id-worlds`/`id-grants`)` | **unverifiable** | Design record summarising #6015 / #1060 invariants without pinning a single checkable constant or symbol. |
  | `DCM-04` | `pkgs/id/book/design/agents-mcp.md:95` | Library-level MCP translator and policy point ship in `crates/id-caps/src/mcp_bridge.rs` and `mcp_policy.rs`, exercised by `pkgs/id/tests/mcp_bridge_e2e.rs` | `pkgs/id/crates/id-caps/src/mcp_bridge.rs:1; `mcp_policy.rs:1`; `pkgs/id/tests/mcp_bridge_e2e.rs:1`` | **holds** | Exact match: all three cited source and e2e test files exist in the repository. |
| `DCM-05` | `pkgs/id/book/design/currency-metering.md:67` | Shipped world CLI defaults include `--world-fuel` `10000000`, `--world-memory-mib` `16`, and `--world-total-memory-mib` `64` | `pkgs/id/crates/id-worlds/src/guest_burn.rs:1309; `pkgs/id/crates/id-cli/src/cli/mod.rs`` | **holds** | Consistent with shipped sandbox defaults audited in batch 2 (`reference/world-host.md`). |
  | `DCM-06` | `pkgs/id/book/design/first-apps.md:23` | `pkgs/id/apps/` holds 42 packaged apps | `pkgs/id/apps/ (66 app subdirectories on disk)` | **drifted** | fix doc: `pkgs/id/apps/` now contains 66 packaged app directories, up from 42. |
