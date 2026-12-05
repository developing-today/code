# Scale & performance hardening — v4 public-server targets

Design record for [#6307](https://github.com/developing-today/code/issues/6307), under the Phase 14 core topic [#6281](https://github.com/developing-today/code/issues/6281) and plan-of-record epic [#6312](https://github.com/developing-today/code/issues/6312).

**Status:** target-selection and evidence-gate design. This record does not set a new public capacity or price promise, change current limits, or authorize a production behavior change.

## Entry condition

The #6307 entry condition is met: the v3 multi-node chaos design for #6306 is merged in [PR #19877](https://github.com/developing-today/code/pull/19877), and #6306 is closed. V3's correctness scenarios and implementation children (#19878–#19881) remain separate from numeric capacity measurement.

## Intent and boundary

Define how Phase 14 will choose and gate public-server targets for worlds per host, members per world, and cost per world-month. A public target is a measured operating point for a named host class and workload, not an assumed limit for every self-hosted machine. Local-first operation and hosted/P2P semantic parity remain fixed; the hosted service is a public backstop, never a technical requirement.

V1 supplies the workload tiers and several measured walls. V2 retains durability, participant and journal limits until relevant host-class evidence exists. V3 defines replication correctness and failure boundaries without choosing throughput targets. V4 adds the target and cost-accounting process and the later CI gate; it does not revise those earlier decisions.

## Evidence ledger

The v1 `1x`, `10x`, and `100x` tiers are workload points. The design explicitly says they are measurement targets, not promises.

| Axis                 | 1x profile                                    | 10x profile                | 100x profile                 | Evidence status                                                                                                                                                                                           |
| -------------------- | --------------------------------------------- | -------------------------- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Worlds per host      | 1,000 idle / 100 active; 20 events/s for 10 s | 10,000 idle / 1,000 active | 100,000 idle / 10,000 active | 1x measured on the reference laptop. 10x has laptop and CI-runner admission walls; neither completed the full 1,000-active load. The qualified server-class 100x attempt recorded a timed-load I/O wall before completing any tasks; no capacity point is selected. |
| History on hot world | 10,000 events                                 | 100,000 events             | 1,000,000 events             | V1 tier definition; per-host completion is reported separately.                                                                                                                                           |
| Hot-world membership | 32 clients                                    | 320 requested              | 3,200 requested              | 256 participants is the current codified cap. A 320-member request hit that cap. Larger tiers are stress points only.                                                                                     |
| Cost per world-month | —                                             | —                          | —                            | No v1/v2/v3 record provides a billed cost basis, workload allocation convention, or per-world monthly measurement.                                                                                        |

V1 records a 1x many-worlds command p99 of 4,549 ms against a 50 ms target. The reference-laptop append-plus-sync baseline is 5,180 µs median (about 193 unbatched appends/s by arithmetic), but this is a pre-group-commit per-world measurement, not the current host-wide capacity. Group commit later landed in #8239. The v1 10x reference-laptop attempt hit its active-world admission wall before full load. The original 4-core GitHub-hosted `ci-runner` attempt also hit its 256-lease wall; after the harness ceiling changed, a separate dispatch-container profile reached a throughput wall (a nominal 10-second load took about 45.6 minutes at 300 active worlds). The matrix below keeps those runner classes and results separate.

The original 100x attempt was unqualified and produced no timed-load result. The terminal #13088 attempt supersedes it: the registered `amd-6` server-class host meets the v1 thread-count and NVMe qualification, assembled 100,000 idle and 10,000 active worlds, then hit a sustained I/O wall during timed load. It acknowledged 345,883 of 2,000,000 offered inputs in 1,008.8 seconds and completed 0 of 10,000 per-world tasks. This is a measured wall on a qualified server-class host, not a completed or selected capacity point.

The reference-laptop baseline is Ryzen 7 7840U, 16 threads, 123 GiB RAM, NVMe-class storage, NixOS. The 10x CI venue is a 4-core GitHub-hosted runner. These are distinct classes: report each in its own column and do not scale one class's result arithmetically into another class's capacity.

## Public-server capacity profile

The terminal evidence below closes the #19835 and #13088 prerequisites. It does not qualify a public capacity target: no host class has a repeated, completed 10x or 100x `many_worlds` profile, and the 320-recipient profile is a benchmark-only fan-out fixture rather than live production membership.

| Host class | Workload and method | Observed metrics and walls | Capacity selection |
| --- | --- | --- | --- |
| Reference laptop (`Ryzen 7 7840U`, 16 threads, 123 GiB RAM, NVMe, NixOS) | V1 1x anchor: 1,000 idle / 100 active worlds, 20 events/s for 10 s; the 1x baseline reports the aggregate p99 but not a run manifest or repeat count. V1 10x attempt: 10,000 idle / 1,000 active worlds, source SHA `f59f94f7ee8b895b8b2f1d48f2045be50e543cc9`, seed 22673 for the generated fixture. [The run bundle](../../pkgs/id/benches/results/2026-11-25T10x-reference-laptop/README.md) includes [`machine.txt`](../../pkgs/id/benches/results/2026-11-25T10x-reference-laptop/machine.txt), the [fixture manifest](../../pkgs/id/benches/results/2026-11-25T10x-reference-laptop/fixture/manifest.json), and [job commands/status](../../pkgs/id/benches/results/2026-11-25T10x-reference-laptop/jobs.json). | 1x many-worlds command p99 was 4,549 ms against the 50 ms target. The 10x `many_worlds` command was attempted once and hit the open-world admission wall after 89.76 s before the full load; the requested 320-member hot world was refused at the codified 256-participant cap. The pre-group-commit append baseline is 5,180 µs median and is not current host-wide capacity. | **Unselected.** The 1x target was missed and the 10x profile did not complete. Keep the 256-participant and 64 MiB journal limits. |
| CI runner (`ci-runner`, 4-core GitHub-hosted) | PR #15095 records source bench binary `fcc1cae304`, runs 45598189927 and 45604414422, and the runner class; the exact tier-sized workload is in the [v1 limits record](../2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md). The PR records run IDs and class, but no instance-level CPU/memory/storage manifest. | The 10,000 idle / 1,000 active tier hit `max_open_worlds=256` in 5/5 attempts; a 257-active boundary run hit the same wall. At 10,000 idle / 256 active, one completed rep delivered 49.7/s of 5,120 offered, with p99 1,007,153 ms. | **Unselected.** The full 10x world profile hit the lease wall; the single at-cap rep is incomplete evidence for a capacity selection. |
| Dispatch-container class (#15056) | After the harness ceiling changed, #15056 recorded a separate 2,500 idle / 300 active / max-open ceiling 364 profile. Keep it separate from the original 4-core CI runner; the issue/comment is the retained run record. | A nominal 10-second timed load took about 45.6 minutes at the 300-active mid-tier profile, a throughput wall. No full-tier result is claimed. | **Unselected.** This mid-tier result does not qualify 10x worlds per host. |
| GitHub Actions `ubuntu-24.04` (`github-actions-ubuntu-24.04`, 4 threads) | #19835 ran [`capacity_profile` and `capacity_transport_iroh`](https://github.com/developing-today/fleet/actions/runs/47496128241) on source SHA `6a5535df30f045773439fea6734b126617074ba8`; commands were `cargo bench --manifest-path pkgs/id/Cargo.toml -p id --bench world_bench -- --only capacity_profile` and `cargo bench --manifest-path pkgs/id/Cargo.toml -p id --bench world_bench -- --only capacity_transport_iroh`, with `ID_BENCH_MACHINE_CLASS=github-actions-ubuntu-24.04`. The loopback profile sampled 20 fan-out rounds per size; the in-process run was one invocation at each of 32/256/320 recipients. Its Fleet log records class and 4 threads, but not CPU model, memory, storage, or instance manifest. | In-process p50/p95/p99 fan-out was 99/136/607 µs (32), 163/207/649 µs (256), and 198/239/688 µs (320), with 0 refusals. Iroh loopback measured 1,393/2,127/7,506 µs, 4,534/4,935/4,958 µs, and 5,713/5,933/6,241 µs respectively, also with 0 refusals. Iroh per-session backlog maxima were 1,801, 14,018, and 17,538 bytes. The benchmark fixture adjusts participant limits and measures one hot world's fan-out, not production world-admission capacity. | **Unselected.** The fan-out profile lacks a full host manifest and is not evidence for worlds per host or live members per world. |
| Qualified server-class (`amd-6`; AMD Ryzen 7 7840U, 16 logical threads / 8 cores, 123 GiB RAM, Samsung SSD 990 PRO 4 TB NVMe, NixOS 26.11) | #13088 run `26904-amd6-100x-many-worlds-20261205T094910Z-main-f692375`, source SHA `f692375c856208f5bcb07378f6e8cc74d35807ff`, seed `0x5891`, one 100x `many_worlds` attempt with sync acknowledgement, 100,000 idle / 10,000 active worlds, 20 events/s/world for 10 s. The [manifest](../../pkgs/id/benches/results/2026-12-05T09-49Z-many-worlds-100x-overload-rerun/run-manifest.json) records the full command, host, workload and phases; the [report](../../pkgs/id/benches/results/2026-12-05T09-49Z-many-worlds-100x-overload-rerun/report.md) and [raw log](../../pkgs/id/benches/results/2026-12-05T09-49Z-many-worlds-100x-overload-rerun/run.log) retain results. | Setup completed: 100,000 idle worlds in 1,162.5 s and 10,000 active worlds in 824.6 s. Timed load acknowledged 345,883 / 2,000,000 inputs in 1,008.8 s (342.8/s observed vs 200,000/s offered), with 0 / 10,000 tasks complete. I/O pressure was 48.95% `some` / 45.16% `full` avg60; 49 GiB remained free, with no OOM or ENOSPC. A separate one-run 1M-event frame profile applied events in 1.464 s (view 79.5 µs and layout 79.0 µs median). Supporting `journal_append_fsync` was 5 repetitions, 8,869.773 µs median; host pressure remained elevated. | **Unselected.** The completed setup and measured I/O wall are useful feasibility evidence, but the timed workload did not complete and no repeated capacity run exists. The 3,200-member tier remains unmeasured. |

Across these classes, 1x/10x/100x remain workload labels, not public promises. The current 256-member cap is codified; the 320-recipient #19835 measurements do not override it, and 3,200-member capacity is unmeasured. No public `worlds per host` or `members per world` range is selected.

The evidence reports idle and active setup counts, but no source reports resident and leased worlds as separate observed counts; the `max_open_worlds` and `max_sessions` values in #13088 are configured ceilings, not census results. #19835 measures one hot world's recipient fan-out, separately from aggregate world counts. Resident worlds, leased worlds, and qualified live-member capacity therefore remain explicitly **unmeasured**.

## Target contract

A target row is publishable only when it names all of the following:

1. **Host class:** CPU model and available threads, memory, storage class, OS/runtime, region/provider where relevant, and the exact runner or instance type. Keep laptop, generic CI, and server-class observations separate.
2. **Workload:** idle, active, leased and resident world counts; per-world event rate; hot-world history; participant/session count; fan-out size and bytes; checkpoint/replay state; replication mode and durability mode. `Worlds per host` must distinguish idle worlds from actively leased worlds; `members per world` must be tested as its own hot-world axis.
3. **Metrics:** offered and completed work, explicit walls/refusals, command and append latency distributions, join latency, resident and peak RSS, journal/checkpoint bytes and time, outbound backlog/age and delivery/refusal counts, and catch-up time where replicas participate. Do not infer a wall from throughput that a run did not complete.
4. **Method:** source commit, fixed seed, command, manifest, warm/cold state, sample count, percentile method, and raw result location. Keep the same workload and host class when comparing revisions. Report a wall as a measured outcome.
5. **Evidence label:** `measured`, `codified`, `derived`, `hypothesis`, or `unmeasured`. A derived value names its input measurements. Hypotheses do not become public target claims or merge-blocking thresholds.

The candidate public profile is selected from repeated measured runs on a qualified public-server host. Its capacity point is the highest sustained profile that meets its declared latency, error, durability and recovery criteria without hiding an admission wall or changing semantics. If no qualified host or result exists, record the range as unselected and keep the current codified limits. Do not advertise 10x/100x tier sizes, 320/3,200 members, or the current 256-member cap as achieved public capacity.

## Cost basis

A “world-month” is meaningful only alongside a named workload and a denominator. Report both:

- **Provisioned-world-month:** billed public-host cost allocated across all worlds provisioned during the profile, including idle-world and shared-control-plane costs.
- **Active-world-month:** the same billed cost divided by active world-hours, with active hours and the workload definition stated. This exposes the effect of idle capacity rather than making it disappear in the allocation.

For each report, separate directly metered compute, memory/residency where billed, durable storage/checkpointing, network egress, and shared control-plane costs. Record region, instance/provider, measurement period, price source and date, discounts/credits, utilization, world-hours, event volume, member/fan-out profile, and any allocation rule for shared cost. State whether a value is invoice-derived, metered, or estimated. Missing invoice or usage inputs leave the value `unmeasured`; a list price or model is an estimate, not an observed public cost.

No cost-per-world-month figure is selected by this record. A single unit cost cannot be detached from the named profile and host class.

## CI and release gates

Use two distinct checks:

1. **Per-change correctness/regression check:** run deterministic, bounded workload fixtures in ordinary CI. This can detect semantic regressions and same-runner relative changes; label the runner class and do not call it public-server capacity evidence.
2. **Capacity qualification:** run the full profile on its qualified host class with the manifest and repeated samples. Select an absolute capacity or cost threshold only after the evidence rows above exist and run-to-run spread is known. The gate compares like host classes and workload profiles; an unavailable or unqualified host yields “not measured,” never a pass.

CI thresholds must come from the merged profile evidence and state their metric, percentile, permitted regression, sample window, and failure wall. No numeric CI threshold is invented here. Merge-gating an unqualified GitHub-hosted runner on a server-class target would be a false pass/fail and is out of scope.

## Preserved invariants and current inputs

- Keep the 64 MiB per-world journal cap, default sync acknowledgement, and 256-participant cap until the matching evidence and separate decisions justify changing them. V2's soft checkpoint byte target remains unselected pending its reference-laptop/server-class matrix.
- Host pressure may refuse work or change timing, but must not change authorization, committed events, or the result of an admitted invocation. Hosted and peer-to-peer paths retain the same semantics and explicit refusal behavior.
- Replication stays single-writer: a replica is read-only, writer-local sync acknowledgement differs from replica terminal commit, and partition does not promote or merge writers. V3's correctness children do not wait for numeric thresholds; numeric target gates do not weaken the v3 oracle.
- Reuse existing evidence work rather than duplicate it: [#19835](https://github.com/developing-today/code/issues/19835) owns host-wide/per-session metrics, [#19836](https://github.com/developing-today/code/issues/19836) owns byte-aware checkpoint triggering and its measured default, and [#13088](https://github.com/developing-today/code/issues/13088) owns the 100x server-class feasibility attempt. These are separate gates with their own owners and queue tasks.

## Implementation breakdown

The following v4 children are filed under #6307 and linked from #6281 and #6312:

1. **Public-server capacity profile and evidence matrix — [#19976](https://github.com/developing-today/code/issues/19976), task 27564.** After #19835 and #13088 reach terminal results, consolidate the 1x/10x/100x workload rows by qualified host class. Choose only evidence-backed public ranges; if a qualifying server-class run is still unavailable, record the wall and leave the target unselected. This child has genuine prerequisites on #19835 and #13088. It does not own the v2 checkpoint default (#19836).
2. **Public world-month cost evidence — [#19977](https://github.com/developing-today/code/issues/19977), task 27565.** Define and produce an auditable provisioned-world-month and active-world-month report for a named public profile, separating billed inputs, allocation assumptions and estimates. It can proceed independently of capacity-profile analysis.
3. **Same-class public-server CI gates — [#19978](https://github.com/developing-today/code/issues/19978), task 27566.** Wire repeatable benchmark results into CI only after the capacity matrix and cost basis exist. Gate measured profile regressions on a qualified, named host class; leave generic-CI correctness checks separate. This child is blocked by children 1 and 2.

**Dependency policy:** children 1 and 2 are parallel; child 1 is blocked by #19835 and #13088; child 3 is blocked by children #19976 and #19977. #19836 blocks neither child unless the selected capacity profile includes a checkpoint-byte target. V3 correctness children #19878–#19881 are independent of numeric capacity gates. The native blocker edges are #19976 blocked by #19835 and #13088, and #19978 blocked by #19976 and #19977.

## Open questions for the evidence tasks

- Which registered host can satisfy the v1 server-class definition, and can it be reserved for repeatable qualification runs?
- Which public deployment billing/usage records expose compute, storage, egress and fixed control-plane costs at a usable period and region granularity?
- What production workload mix represents a month of public-backstop use: active-world fraction, event rate, membership, fan-out, retention and idle duration?
- After repeated runs exist, what percentile and regression envelope is stable enough to block merges without hiding meaningful regressions?

## Sources

- [V1 stress program and measured limits](../2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md), especially the 1x anchors, tier table, measured limits, host classes and run protocol.
- [V2 growth policy](../2026-12-04T21-02-40Z_design_scale_perf_growth_policy_v2/2026-12-04T21-02-40Z_design_scale_perf_growth_policy_v2.md), especially current evidence, participant limits, host metrics and open questions.
- [V3 multi-node chaos outline](../2026-12-04T21-37-32Z_design_scale_perf_multinode_chaos_v3/2026-12-04T21-37-32Z_design_scale_perf_multinode_chaos_v3.md), especially the single-writer model and separation of correctness from capacity thresholds.
- [#13088 server-class feasibility](https://github.com/developing-today/code/issues/13088), [#19835 host/session evidence](https://github.com/developing-today/code/issues/19835), [#19836 checkpoint evidence](https://github.com/developing-today/code/issues/19836), and [#8239 group commit](https://github.com/developing-today/code/issues/8239).
- [#1240 Phase 14 principles](https://github.com/developing-today/code/issues/1240), [#6281 core topic](https://github.com/developing-today/code/issues/6281), and [#6312 plan-of-record epic](https://github.com/developing-today/code/issues/6312).
