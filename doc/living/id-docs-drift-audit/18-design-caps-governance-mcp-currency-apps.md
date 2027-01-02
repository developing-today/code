# ID Docs Drift Audit — Slice 18: Design (Caps, Governance, MCP, Currency, First Apps)

- **Snapshot commit**: `c0f75384b58a642742537eae175b32c6f73a91a1` (prior snapshot `1b93b986bf18217d0c3c6d4c06e849bc0998e9ce`)
- **Generated (UTC)**: `2027-01-01T03:37:00Z` (prior `2026-12-31T16:36:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`c0f75384b5`, 2027-01-01 UTC):** Re-audited statically against `c0f75384b58a642742537eae175b32c6f73a91a1` (`compiled_by_producer: false`). `DCM-06` drift has widened further: `pkgs/id/book/design/first-apps.md:35,82` still cites **379** packaged apps in the generated roster, while `pkgs/id/apps/` now holds **393** immediate-child `app.toml` manifests on `main` (up from 387 at `1b93b986bf`, lag `+14`). `DCM-01` (`declaration.rs:39,41,709`), `DCM-02` (`id-config/src/lib.rs:245-251,706,911`), `DCM-04`, and `DCM-05` continue to hold verbatim; `DCM-03` remains unverifiable.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/design/capabilities-providers.md`, `pkgs/id/book/design/governance-capabilities.md`, `pkgs/id/book/design/agents-mcp.md`, `pkgs/id/book/design/currency-metering.md`, `pkgs/id/book/design/first-apps.md`
- **Total checkable behavioural/structural claims extracted**: 6
- **Verdicts**: `4` holds | `1` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                     | Claim summary                                                                                                                                                                                                                | Code `file:line` (symbol)                                                                                        | Verdict          | Disposition / Notes                                                                                                           |
| -------- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `DCM-01` | `pkgs/id/book/design/capabilities-providers.md:92`  | `crates/id-caps/src/declaration.rs` implements lifecycle states `Filed`, `Admitted`, `Live`, `Suspended`, `Superseded`, `Stale`, `Tombstoned` with signing domains `id.provider-manifest.v1` and `id.provider-withdrawal.v1` | `pkgs/id/crates/id-caps/src/declaration.rs:39,41,709` (`MANIFEST_DOMAIN`, `WITHDRAWAL_DOMAIN`, `LifecycleState`) | **holds**        | Exact match on all 7 lifecycle states and both signing domain constants.                                                      |
| `DCM-02` | `pkgs/id/book/design/capabilities-providers.md:95`  | `id-config` requires `ceilings` (`max_hops`, `max_bytes`, `max_time_ms`, `max_fan_out`) and rejects widening overrides with `CeilingWidened`                                                                                 | `pkgs/id/crates/id-config/src/lib.rs:245-251,706,911` (`ConfigError::CeilingWidened`)                            | **holds**        | Exact match on ceiling fields and `CeilingWidened` rejection.                                                                 |
| `DCM-03` | `pkgs/id/book/design/governance-capabilities.md:42` | Grant mutations obey journal/version upgrade, writer lease, and replica mutation fences; absent grants mean empty (design record)                                                                                            | `pkgs/id/crates/id-worlds/src/lib.rs:1` (`id-worlds`/`id-grants`)                                                | **unverifiable** | Design record summarising #6015 / #1060 invariants without pinning a single checkable constant or symbol.                     |
| `DCM-04` | `pkgs/id/book/design/agents-mcp.md:95`              | Library-level MCP translator and policy point ship in `crates/id-caps/src/mcp_bridge.rs` and `mcp_policy.rs`, exercised by `pkgs/id/tests/mcp_bridge_e2e.rs`                                                                 | `pkgs/id/crates/id-caps/src/mcp_bridge.rs:1`; `mcp_policy.rs:1`; `pkgs/id/tests/mcp_bridge_e2e.rs:1`             | **holds**        | Exact match: all three cited source and e2e test files exist in the repository.                                               |
| `DCM-05` | `pkgs/id/book/design/currency-metering.md:67`       | Shipped world CLI defaults include `--world-fuel` `10000000`, `--world-memory-mib` `16`, and `--world-total-memory-mib` `64`                                                                                                 | `pkgs/id/crates/id-worlds/src/guest_burn.rs:1373`; `pkgs/id/crates/id-cli/src/cli/mod.rs`                        | **holds**        | Consistent with shipped sandbox defaults audited in batch 2 (`reference/world-host.md`).                                      |
| `DCM-06` | `pkgs/id/book/design/first-apps.md:35,82`           | Generated roster tracks `379` packaged apps in `pkgs/id/apps/`                                                                                                                                                               | `pkgs/id/apps/` (`393` immediate-child `app.toml` manifests on disk)                                             | **drifted**      | fix doc: `pkgs/id/apps/` now contains `393` packaged app manifests (up from `379` cited in `first-apps.md:35,82`, lag `+14`). |

## Re-runnable Verification Method

```bash
grep -n 'provider-manifest\|provider-withdrawal\|pub enum LifecycleState' pkgs/id/crates/id-caps/src/declaration.rs
grep -n 'CeilingWidened' pkgs/id/crates/id-config/src/lib.rs
ls -1 pkgs/id/apps/*/app.toml | wc -l
```

## Notes

- Provider lifecycle states, signing domains, config ceiling invariants, and MCP bridge/policy paths all match live code at `c0f75384b5`.
- `design/first-apps.md:35,82` still states the generated roster contains `379` packaged apps; `pkgs/id/apps/` now holds `393` immediate-child `app.toml` manifests.

## Current-main verification and living-spec pointers

Verified at `c0f75384b58a642742537eae175b32c6f73a91a1` (2027-01-01 UTC):

- **`DCM-06` drift widened**: [`pkgs/id/book/design/first-apps.md`](../../../pkgs/id/book/design/first-apps.md) lines `35` and `82` still cite **379** packaged apps, while `pkgs/id/apps/` now contains **393** immediate-child `app.toml` manifests on `main` (up from 387 at `1b93b986bf`, lag `+14`).
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).
