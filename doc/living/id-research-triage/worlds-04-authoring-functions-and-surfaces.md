# Research-Inventory Triage — Worlds & Runtime Part 4: Authoring, Dynamic Functions, & Surfaces

- **Snapshot commit**: `d1e7f23763b0c44ba2925e671ee868f507f3840c`
- **Generated (UTC)**: `2026-12-09T21:49:10Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `worlds-and-runtime` + `operations` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0251`, `IDEA-0254`, `IDEA-0260`, `IDEA-0263`, `IDEA-0264`, `IDEA-0266`, `IDEA-0267`, `IDEA-0275`, `IDEA-0277`, `IDEA-0456`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21535`, `#21537`, `#21484`, `#5541`, `#5964`, `#5996`) and `pkgs/id/crates/id-worlds/src/world_dev.rs:46`, `pkgs/id/crates/id-core/src/presentation_policy.rs:35`, `pkgs/id/crates/id-worlds/src/world_session/gesture.rs:27`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (2026-12-27 at `785d29835c`)**: Major portions of Packets **W4-A**, **W4-B**, and **W4-C** have landed on `main` since the `d1e7f23763` triage snapshot:
>
> - **Packet W4-A (`IDEA-0260`, `IDEA-0277`, `IDEA-0456`)**: The `id world dev` local scratch-world harness is implemented in `pkgs/id/crates/id-worlds/src/world_dev.rs` (`DevSources`, `DevScratchWorld`, `FixtureGate`, `DevReport`, `run_dev_once`); `<3000ms` p95 save-to-active optimization (`#5541`) and interactive journal time-travel stepping (`IDEA-0456`) remain open.
> - **Packet W4-B (`IDEA-0254`, `IDEA-0264`)**: Versioned dynamic function registration, tick-boundary hot-swap, budgeted execution, and tick driving are implemented in `pkgs/id/crates/id-worlds/src/world_functions.rs` (`FunctionRegistry`, `publish`, `tick_boundary`, `Swap`), `pkgs/id/crates/id-worlds/src/world_function_host.rs` (`FunctionHost`, `TickBudget`, `BudgetScope`, `FunctionInvocation`), and `pkgs/id/crates/id-worlds/src/world_function_tick.rs` (`FunctionTickDriver`, `BindingRecord`, `FunctionTickLog`).
> - **Packet W4-C (`IDEA-0251`, `IDEA-0263`, `IDEA-0266`, `IDEA-0267`)**: World entity handoff coordination is implemented in `pkgs/id/crates/id-worlds/src/world/coordinator.rs` (`EntityOwner`, `HandoffStage`, `ActiveHandoff`, `HandoffCompletion`, `ReconcileOutcome`) and the presentation rung fallback resolver is implemented in `pkgs/id/crates/id-core/src/presentation_fallback.rs` (`RenderedArt`, `FallbackCandidate`, `FallbackPlan::resolve`, `ResolvedFallback`); `pkgs/id/crates/id-worlds/src/world_session/gesture.rs` still returns `multi_touch_deferred` (`IDEA-0263`), and Packet **W4-D** (`IDEA-0275`, 6-app 33-transition renderer-independent transcript suite) remains open.

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                      |
| ----------- | ---- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0251` | 3    | **Clustered -> Packet W4-C** | Concurrent world sessions via a client-side coordinator managing multiple worlds/servers from one client.                    |
| `IDEA-0254` | 3    | **Clustered -> Packet W4-B** | Dynamic user functions and v1 hot-swap inside worlds (`#5964` compile pipeline, `#5996` hot-swap decision).                  |
| `IDEA-0260` | 3    | **Clustered -> Packet W4-A** | `id world dev` local authoring loop against real seams (`#558`).                                                             |
| `IDEA-0263` | 3    | **Clustered -> Packet W4-C** | Multi-touch input in world session gesture subset (currently refused as `multi_touch_deferred` in `gesture.rs:27`).          |
| `IDEA-0264` | 3    | **Clustered -> Packet W4-B** | Per-user function mapping for bot battles, strategy hot-switching, and human+AI composition under fuel-budget fairness.      |
| `IDEA-0266` | 3    | **Clustered -> Packet W4-C** | Portable world surfaces under controlled execution profiles bounding surface actions.                                        |
| `IDEA-0267` | 3    | **Clustered -> Packet W4-C** | Presentation fallback resolver choosing between rungs (`presentation_policy.rs:35`).                                         |
| `IDEA-0275` | 3    | **Clustered -> Packet W4-D** | Six-app transcript suite (33 hand-authored transitions checked independently of guest or renderer).                          |
| `IDEA-0277` | 3    | **Clustered -> Packet W4-A** | `id world dev` save-to-active latency optimization (`5366ms` measured vs `3000ms` p95 target in `world_dev.rs:46`, `#5541`). |
| `IDEA-0456` | 3    | **Clustered -> Packet W4-A** | Time-travel debugging from journals (deterministic replay as a developer tool for world/app authors).                        |

## 2. Issue-Ready Packets

### Packet W4-A: `id world dev` authoring loop, `<3000ms` p95 save-to-active optimization (`#5541`), and journal time-travel debugger

- **Proposed title**: `perf(id-worlds): optimize id world dev save-to-active latency (<3000ms p95, #5541) and add journal time-travel debugger`
- **Covers**: `IDEA-0277`, `IDEA-0260`, `IDEA-0456`
- **Problem statement**: `world_dev.rs:46` misses its 3,000ms p95 save-to-active target (measured 5,366ms), the `id world dev` authoring loop needs end-to-end local seam polish (`#558`), and authors lack deterministic journal time-travel debugging (stepping backward/forward through recorded runs).
- **Dedupe evidence**: Checked open issues; neither the `world_dev.rs:46` p95 latency regression nor journal time-travel debugging is filed.
- **Acceptance sketch**:
  1. Profile and optimize incremental compile/reload in `world_dev.rs` until the Phase 5 benchmark passes `<3000ms` p95.
  2. Add `id world replay --step` time-travel debugging over recorded journals.

### Packet W4-B: Dynamic user functions (`#5964`), v1 hot-swap (`#5996`), and per-user function mapping

- **Proposed title**: `feat(id-worlds): implement dynamic user functions (#5964), v1 hot-swap (#5996), and fuel-fair per-user function mapping`
- **Covers**: `IDEA-0254`, `IDEA-0264`
- **Problem statement**: Interactive bot battles and human+AI composition require dynamic user-supplied functions compiled through `#5964`, hot-swapped cleanly via `#5996`, and scheduled per-tick per user under strict fuel-budget fairness.
- **Dedupe evidence**: Checked open `id-worlds` issues; no active issue implements `#5964`/`#5996` dynamic user functions or per-user function mapping.
- **Acceptance sketch**:
  1. Wire the dynamic function compile/verify pipeline and atomic v1 hot-swap transition.
  2. Add per-user function slots with isolated per-tick fuel budgets and a bot-battle integration test.

### Packet W4-C: Multi-world client coordinator, presentation fallback resolver, portable surface profiles, and multi-touch gestures

- **Proposed title**: `feat(id-core,id-worlds): add multi-world client coordinator, presentation fallback resolver, surface execution profiles, and multi-touch gestures`
- **Covers**: `IDEA-0251`, `IDEA-0267`, `IDEA-0266`, `IDEA-0263`
- **Problem statement**: Clients lack a coordinator for concurrent multi-world sessions, `presentation_policy.rs:35` validates overrides without a fallback rung resolver, portable surfaces need bounded execution profiles, and `gesture.rs:27` defers multi-touch/pinch gestures.
- **Dedupe evidence**: `#21535`/`#21537` cover semantic/1–2 component lowering and `#21484` covers OpenDoc/Bento layout; `presentation_policy.rs:35` rung selection, concurrent multi-world client coordination, and `gesture.rs:27` multi-touch remain un-issued.
- **Acceptance sketch**:
  1. Implement the rung fallback resolver in `presentation_policy.rs` and bounded portable surface execution profiles.
  2. Add multi-world session coordinator and opt-in multi-touch gesture handling behind `gesture.rs`.

### Packet W4-D: Six-app renderer-independent transcript suite (33 transitions)

- **Proposed title**: `test(id-worlds): add six-app renderer-independent transcript suite (33 expected state transitions)`
- **Covers**: `IDEA-0275`
- **Problem statement**: The 13 staged app fixtures need six hand-authored end-to-end play/edit scenarios asserting 33 expected state transitions checked independently of any specific guest implementation or renderer.
- **Dedupe evidence**: `#21551`–`#21554` build starter conformance apps; the 33-transition renderer-independent transcript suite (`research-playbook.md`) is un-issued.
- **Acceptance sketch**:
  1. Author the 6 scenarios (33 transitions) as declarative transcripts and run them in CI against reference guests.
