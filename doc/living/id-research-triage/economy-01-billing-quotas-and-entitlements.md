# Research-Inventory Triage — Economy Part 1: Metering, Quotas, Gallery, & Correctness

- **Snapshot commit**: `1fa949378b2941fc14ec377e250676f6400b8784`
- **Generated (UTC)**: `2026-12-09T23:31:13Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 14 un-issued `economy` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0046`, `IDEA-0047`, `IDEA-0049`, `IDEA-0388`, `IDEA-0395`, `IDEA-0398`, `IDEA-0400`, `IDEA-0401`, `IDEA-0405`, `IDEA-0407`, `IDEA-0410`, `IDEA-0412`, `IDEA-0413`, `IDEA-0414`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21550`, `#6005`, `#6293`, `#6294`, `#3811`, `#2046`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`2026-12-30`, re-verified at `7a5c5038e12d`)**: Packet E1-F has landed and Packets E1-A and E1-D are `partially-landed` in `pkgs/id/book/research/idea-inventory.toml`:
>
> - **`IDEA-0395` & `IDEA-0407` (Packet E1-F — `landed`)**: Exact wide supply-audit arithmetic for full-width ledger counters landed in `pkgs/id/src/currency/reconcile.rs` (422 lines; `audit_currency`, `matches`, `difference`, `is_clean`, `#13542` / PR `#13565`), and cumulative media-retention frame rejection before buffer extension or credit consumption landed in `pkgs/id/crates/id-store/src/media.rs` (1,013 lines; `MediaError`, `for_bytes`, `check`, `#13540` / PR `#13604`).
> - **`IDEA-0046`, `IDEA-0410`, `IDEA-0412`, & `IDEA-0413` (Packet E1-A — `partially-landed`)**: Metered fuel budget lifecycle (quote, reserve, execute, settle) landed in `pkgs/id/crates/id-caps/src/fuel_budget.rs` (1,002 lines; `FuelQuote`, `ExecutionOutcome`, `Measurement`, `SettlementReceipt`, `BudgetGrant`, `GrantBalance`, `BudgetRefusal`, `#22100`) alongside `pkgs/id/crates/id-caps/src/quota_cap/mod.rs` (1,030 lines); versioned host metering schedules and per-function metering landed in `pkgs/id/crates/id-caps/src/metering_schedule.rs` (836 lines; `WorkDimension`, `HostUnits`, `WorkSample`, `Priced`, `MeteringError`, `#23061`) with contract tests in `pkgs/id/crates/id-caps/tests/wants_protocol_metering_schedule_contract.rs`; and Tier 2 world-cache pins plus compile-credit charging/gating landed in `pkgs/id/crates/id-worlds/src/world_cache_pins.rs` (350 lines; `Pin`, `PinRefusal`, `PinLedger`, `#23061`) and `pkgs/id/crates/id-worlds/src/compile_credits.rs` (330 lines; `BucketLimits`, `Admission`, `CreditCharge`, `CreditLedger`, `#23061`).
> - **`IDEA-0405` (Packet E1-D — `partially-landed`)**: Explicit platform contexts and mechanical capability ceiling checks for pure libraries landed in `pkgs/id/crates/id-caps/src/platform_context.rs` (389 lines; `PlatformTarget`, `CeilingTable`, `#23139`) with contract tests in `pkgs/id/crates/id-caps/tests/wants_protocol_platform_context_contract.rs`.
> - **Still open**: Packet E1-B (`IDEA-0398`), Packet E1-C (`IDEA-0049`), Packet E1-E (`IDEA-0400`), and remaining unlanded slices of Packets E1-A and E1-D.

## 1. Entry Accounting Table (14 Entries)

| Entry ID    | Tier | Disposition                                  | Target Packet / Existing Issue / Reason                                                                                          |
| ----------- | ---- | -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0046` | 2    | **Clustered -> Packet E1-A**                 | Metered fuel budget lifecycle (quote, reserve, execute, settle) with narrowing child grants and idempotency receipts.            |
| `IDEA-0047` | 2    | **Flagged: programme gating policy**         | Product lines held behind named triggers in the results-first plan — roadmap gating policy, not a standalone engineering ticket. |
| `IDEA-0049` | 2    | **Clustered -> Packet E1-C**                 | Program ecosystem v2/v3: gallery registry/update channels (`#6293`) and hosted public gallery (`#6294`).                         |
| `IDEA-0388` | 3    | **Flagged: architectural boundary decision** | Currency as deliberate centralised exception behind gateway API — boundary policy reflected across Packets E2-A..E2-D.           |
| `IDEA-0395` | 3    | **Clustered -> Packet E1-F**                 | Exact supply-audit arithmetic (replace saturating `u128` at `2^127-1` with exact signed/checked difference).                     |
| `IDEA-0398` | 3    | **Clustered -> Packet E1-B**                 | Hosted binding `meter_rollup` population (`#3811`) and `#2046` tier numeric parameters.                                          |
| `IDEA-0400` | 3    | **Clustered -> Packet E1-E**                 | Convert remaining production `serde_json` parse sites to the duplicate-key-refusing gate (`JSON_PARSE_INVENTORY`).               |
| `IDEA-0401` | 3    | **Deduped -> open `#21550` / `#6005`**       | Data-only moderation packs and preset tiers (`#6005`) are covered by `#21550` and `#6005`.                                       |
| `IDEA-0405` | 3    | **Clustered -> Packet E1-D**                 | Explicit platform contexts for pure libraries with mechanical subset checks and per-version capability ceilings.                 |
| `IDEA-0407` | 3    | **Clustered -> Packet E1-F**                 | Reconcile two library correctness findings (currency supply audit + cumulative media-retention) before new build stages.         |
| `IDEA-0410` | 3    | **Clustered -> Packet E1-A**                 | Two-level metering (burst bucket + hard per-tick ceiling) and per-function metering records routed by function class.            |
| `IDEA-0412` | 3    | **Clustered -> Packet E1-A**                 | Versioned host metering schedule (rows visited, bytes hashed, frames decoded) with calibration fixture distinct from guest fuel. |
| `IDEA-0413` | 3    | **Clustered -> Packet E1-A**                 | World cache Tier 2 pinning (P3) and metering-based charging/delay/gating (currently logged-only in P1).                          |
| `IDEA-0414` | 3    | **Deduped -> open `#21550` / `#6005`**       | Moderation-as-library with per-world parameterisation is covered by `#21550` and `#6005`.                                        |

## 2. Issue-Ready Packets

### Packet E1-A: Metered fuel lifecycle, two-level/host metering schedules, and Tier 2 cache charging/gating

- **Proposed title**: `feat(id-worlds,id-caps): implement quote/reserve/settle fuel lifecycle, versioned host metering schedule, and Tier 2 cache charging`
- **Covers**: `IDEA-0046`, `IDEA-0410`, `IDEA-0412`, `IDEA-0413`
- **Problem statement**: Metering is currently logged-only in P1 without quote/reserve/execute/settle fuel accounting, per-function burst+tick ceilings, versioned host work dimensions, or Tier 2 cache pinning and charging.
- **Acceptance criteria**:
  1. Implement quote/reserve/execute/settle fuel lifecycle with narrowing child grants and durable idempotency receipts.
  2. Add versioned host metering dimensions with calibration fixtures and enforce burst/tick ceilings plus Tier 2 pinning/gating.

### Packet E1-B: Hosted binding `meter_rollup` (`#3811`) and `#2046` tier parameters

- **Proposed title**: `feat(id-host): populate hosted binding meter_rollup (#3811) and finalize #2046 tier parameters`
- **Covers**: `IDEA-0398`
- **Problem statement**: Hosted bindings leave `meter_rollup` as `None` until provisioning/metering populates it, and `#2046` tier limits remain undecided.
- **Acceptance criteria**:
  1. Populate `meter_rollup` in hosted bindings and codify concrete `#2046` tier parameter defaults.

### Packet E1-C: Program ecosystem v2/v3 gallery, update channels (`#6293`), and hosted public gallery (`#6294`)

- **Proposed title**: `feat(id-gallery): build v2 gallery update channels (#6293) and v3 hosted public gallery (#6294)`
- **Covers**: `IDEA-0049`
- **Problem statement**: Installed worlds lack gallery update channels (`#6293`) and users lack a curated public gallery with categories and search (`#6294`).
- **Acceptance criteria**:
  1. Implement versioned gallery update channels for installed worlds and define the v3 hosted public gallery index.

### Packet E1-D: Explicit platform contexts and mechanical capability ceilings for pure libraries

- **Proposed title**: `feat(id-caps): enforce explicit platform context parameters and mechanical capability ceilings for pure libraries`
- **Covers**: `IDEA-0405`
- **Problem statement**: Pure libraries must receive capabilities only through explicit context parameters with mechanical subset checks against per-version platform ceilings.
- **Acceptance criteria**:
  1. Enforce explicit platform context passing and automated subset checks against declared platform version ceilings.

### Packet E1-E: JSON unique-key gate conversion (`JSON_PARSE_INVENTORY`)

- **Proposed title**: `security(id): migrate remaining production serde_json parse sites to duplicate-key-refusing gate`
- **Covers**: `IDEA-0400`
- **Problem statement**: Several production `serde_json` parse sites still bypass the duplicate-key-refusing gate tracked in `JSON_PARSE_INVENTORY`.
- **Acceptance criteria**:
  1. Route all remaining production parse sites through the duplicate-key-refusing gate and assert zero regressions in CI.

### Packet E1-F: Exact supply-audit arithmetic and cumulative media-retention correctness reconciliation

- **Proposed title**: `fix(id-economy,id-store): replace saturating u128 supply-audit arithmetic and reconcile cumulative media-retention finding`
- **Covers**: `IDEA-0395`, `IDEA-0407`
- **Problem statement**: The reconciliation net helper saturates `u128` counters at `2^127-1` before comparing (masking `M+2` vs `M+1` discrepancies), and the cumulative media-retention correctness finding needs an independent acceptance criterion.
- **Acceptance criteria**:
  1. Replace saturating subtraction with exact signed/big-int comparison and add boundary tests at `2^127-1`.
  2. File and verify an independent acceptance test for cumulative media-retention correctness.

## 3. Fleet Schedule & Drift-Governance Cross-References

- **Canonical fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 7 Cloudflare Worker cron triggers L1015–L1049 (19 rows listed; heading says 17 entries); Surface 4 GitHub Actions schedules L801–L922 (heading `107 entries`) matching 107/107 top-level `on.schedule` workflows across 202 `.github/workflows/*.yml` files at `7a5c5038e12d`, including `.github/workflows/tofu-cloudflare.yml`).
- **Scheduled drift & docs verification workflows**: [`.github/workflows/drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *`, `workflow_dispatch`), [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *`, `workflow_dispatch`), [`.github/workflows/id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, `workflow_call`, `push` to `main`, cron `17 7 * * *`, `workflow_dispatch`).
