# Evaluate migration placement before automating it

The Akkio supplement in [#27644](https://github.com/developing-today/code/issues/27644) suggests using sustained locality evidence to choose a placement. For ID, treat that as a candidate planner, not as a change to residency or to the migration transaction.

- **Placement chooses among already allowed destinations.** A popular location is not permission to copy there. Apply destination eligibility before considering any benefit; the store still checks its signed plan and the existing residency rules when executing.
- **The existing evidence is local.** The [blob migration tests](../../../pkgs/id/crates/id-store/src/blob_migration/tests.rs) reopen a store after planned and staged interruptions, refuse widening or incomparable residency without a valid waiver, and exercise reexecution without duplicates. They do not select a destination from a live workload or measure the economics of changing it.
- **An offline comparison should precede an automatic policy.** Replay the same synthetic trace through a fixed-placement baseline and a dry-run candidate planner. Include a sustained locality shift, short alternating bursts, an ineligible destination with the highest demand, and a destination with no spare capacity. Hold allowed destinations and object sizes fixed. Report proposed moves, repeated reversals, bytes that would need moving, and requests that would become local. Do not count observed savings from a counterfactual trace as service latency gains.

Advance only if sustained demand improves locality under an explicit byte budget without oscillation on the alternating trace, and the ineligible destination is never proposed. This is a read-only planning experiment; do not create a waiver, move a real object, or change the live policy on the strength of the result.

## Decision after the toy trial

The [sustained and alternating traces](https://github.com/developing-today/code/pull/27860)
in `pkgs/id/examples/id-netsim/placement_trial.rs` (`replay`,
`sustained_locality_improves_without_looking_at_future_requests`,
`one_window_policy_reverses_but_two_windows_ignore_alternating_bursts`, and
`impossible_destinations_remain_ineligible_despite_higher_demand`, runnable
via `pkgs/id/examples/id-netsim/verify.sh`) support testing a two-window rule,
not adopting it automatically. With demand returning to the original region,
the [budget fixture](https://github.com/developing-today/code/pull/27870)
(`one_move_budget_can_lose_to_fixed_placement_when_demand_returns`) served
100 local requests by staying put, 60 with only the outward move, and 120
when both moves fit. Delaying a proposal avoids some reversals but does not
make the first move safe under a capped budget.

Keep the policy offline. In a broader comparison, vary the length of the
first shift and the available budget independently. Report the loss against
fixed placement over the whole trace, not just the gain in the first hot
window. Record whether a possible return fits the budget without actually
reserving bytes or approving a destination. No production thresholds are
established by the one-object fixture.

## Schedule-registry cross-reference

Recurring placement-build and ID verification jobs adjacent to this migration-placement evidence note are tracked in [doc/fleet-schedule-registry.md](../../fleet-schedule-registry.md):

- **Surface 4 (GitHub Actions schedules):**
  - `placement-build.yml` (`23 7 * * *` daily UTC + `workflow_dispatch`).
  - `id-check.yml` (`41 8 * * *` daily UTC + `workflow_dispatch`).
  - `id-docs.yml` (`pull_request`, `push` to `main`, `17 7 * * *` daily UTC + `workflow_dispatch`).
  - `id-bench.yml` (`17 7 * * *` daily UTC + `workflow_dispatch`).

## Living Roc Host ABI Cross-Reference

ID store migration placement evidence and world-host workloads under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `40a4b5a5469e`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
