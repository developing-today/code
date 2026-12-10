# Scale & performance hardening — v2 growth policy

Design record for [#6305](https://github.com/developing-today/code/issues/6305), under the Phase 14 core topic [#6281](https://github.com/developing-today/code/issues/6281) and plan-of-record epic [#6312](https://github.com/developing-today/code/issues/6312). It takes the growth-policy and degradation-ladder work explicitly handed off by the v1 stress design in [#6304](https://github.com/developing-today/code/issues/6304).

## Intent and boundary

Keep world journals recoverable and bounded while controlling durable-write contention, live presence fan-out, and guest work as one host approaches its measured limits. Preserve local-first operation and make overload behavior observable and explicit.

This is a policy design. It does not change the journal format, relax append durability, select a production host class, increase the default world/member limits, or implement the separate group-commit work in [#8239](https://github.com/developing-today/code/issues/8239). The 10x/100x tiers in the v1 record are measurement targets, not production capacity promises.

## Current evidence

- `FileJournal` appends one JSONL entry and, by default, syncs it before acknowledging. The production journal cap is 64 MiB. A checkpoint-capable world replaces its history with a snapshot; the default event trigger is 1,000 committed events. A world that cannot checkpoint retains its journal and eventually receives an explicit refusal before an append would cross the cap.
- A checkpoint is not just a file rewrite: the host probes the program snapshot, writes a complete replacement journal beside the original, syncs it, renames atomically, and syncs the parent directory. If a checkpoint cannot be produced or safely installed, the previous journal remains authoritative. The world core also bounds retained events, snapshot bytes, participants, and the open-presence set represented in a checkpoint.
- The v1 committed baseline measures append+sync at 5,180 µs median (about 193 unbatched appends/s by arithmetic) and compaction at 10,972 µs median for a 2,000-entry journal. The 100,000-entry memory profile records an 89.36 MiB compaction peak over pre-operation RSS. These numbers are host- and workload-specific.
- The latest reference-laptop #557 run in `pkgs/id/benches/BASELINES.md` reached roughly 1,998 completed events/s for 1,000 idle / 100 active worlds at 20 events/s per active world, with 11.6–11.9 ms p99 command latency against a 50 ms target. This does not establish the capacity of another host class or a single hot world.
- The `session_fanout` baseline is 1.437 µs per in-process delivery for 32 clients × 100 rounds. The benchmark has no transport adapter, so it is not a network egress or safe-membership limit.
- The merged F11.7 metrics core exposes per-world append and command latency histograms, checkpoint duration, frame bytes, queue depth, sessions, and participants through `id world stats`. The hotness report uses at least three sustained snapshots; its default warning/critical p95 thresholds are 2/10 ms for journal append and 10/50 ms for command latency. It ignores the lifetime queue-depth maximum when evaluating growth. It does not yet report host-wide append pressure or per-session outbound backlog. The remaining Prometheus/tracing work named on #553 is separate and is not a prerequisite for the v2 policy.

## Decisions

### 1. Bound replay with both an event trigger and a byte trigger

Keep the existing event-count checkpoint interval as the replay-work backstop. Add a soft journal-byte trigger, evaluated before the 64 MiB hard cap, so large entries cannot consume the full budget between count-based checkpoints. The first implementation should make the soft target configurable per host/world policy and choose its default from the measured compaction-memory profile; do not infer a safe byte threshold from the 2,000-entry latency baseline alone.

When the trigger fires, checkpoint only if the world can produce and pass the existing snapshot probe. Successful replacement keeps the same atomic write/sync/rename/directory-sync contract. A failed, unsupported, or over-limit checkpoint records a reason and leaves the old journal intact. The hard cap remains the final safety bound; an uncheckpointable world is refused before an append that would cross it. No accepted append is silently dropped to meet a growth target.

### 2. Separate durability, journal size, and scheduling budgets

Do not raise the 64 MiB hard cap or change `JournalAckMode::Sync` as part of v2. The 64-entry batched acknowledgement mode has an explicit loss window and remains an opt-in durability decision; it is not an automatic overload response. Keep group commit and its durability proof in #8239.

Use three different signals for three different controls:

| Budget                              | Signal                                                                                    | Control                                                                                                                                    |
| ----------------------------------- | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Replay and journal bytes, per world | Events since checkpoint, current journal bytes, checkpoint outcome/duration               | Checkpoint earlier; if it cannot safely compact, preserve the journal and approach the hard cap visibly                                    |
| Sustained per-world work            | Existing `HotnessReport`: queue trend, command rate, command p95, append p95              | Enter or leave a documented pressure level only after sustained samples; never react to a lifetime maximum or one spike                    |
| Shared host capacity                | Aggregate durable append rate/latency, active worlds, session/frame load, and queued work | Backpressure new work before the host-wide target is exceeded; do not sum per-world ceilings as if they were independent hardware capacity |

Add the missing host aggregate and per-session outbound backlog observations before selecting host-wide thresholds. Surface the active pressure level and the signal that caused it through the existing stats/metrics path. Preserve the existing approximate p95 and sampling limitations in reports; do not present them as exact SLO measurements.

### 3. Keep presence and fan-out bounded, visible, and resumable

Retain the current default per-world participant limit of 256 until the 256-member workload is measured across the relevant host classes. The 32-client in-process baseline is a starting comparison only. Treat 320 and 3,200 members as stress points to measure, not limits to advertise.

Budget fan-out by both recipient count and encoded bytes. A send that cannot fit the per-session outbound budget must leave an observable backlog or return a retryable capacity result before the recipient is considered delivered. Record the oldest queued frame, bytes queued, delivery latency, and explicit drop/refusal reason. Do not increase membership by dropping a member, changing authorization, or claiming delivery that did not occur.

### 4. Use an explicit degradation ladder

The overload ladder sheds replaceable work before authoritative state, in the order already identified by v1:

1. **Presence detail:** coalesce superseded ephemeral presence snapshots for the same participant. Preserve join/leave, revocation, authorization, and the final current presence state; never coalesce a transition that changes who may read or write.
2. **History depth:** cap a single history response to the configured page/result budget and return the existing cursor/truncation signal. Retain the durable journal and allow the caller to continue from the cursor.
3. **Guest work:** stop admitting new guest invocations or return an explicit retryable overload result before dispatch. Keep the per-call fuel limit fixed for admitted calls; do not lower it dynamically mid-call or silently change deterministic program results. A later versioned world policy may choose a smaller fixed fuel ceiling for new work.

The world owner chooses the durable policy and any versioned per-world limits. The host enforces those limits from sustained metrics. A host-local pressure event may change timing or produce an explicit capacity refusal, but it must not change authorization, committed events, or the result of an invocation that was admitted. Hosted and peer-to-peer paths use the same rules and response semantics.

## Implementation breakdown

1. **[#19835](https://github.com/developing-today/code/issues/19835) — capacity evidence; task 27518.** Add bounded host-wide and per-session metrics for durable writes, outbound backlog, fan-out delivery time, and checkpoint bytes/outcomes. Keep instrumentation allocation-free on hot paths and expose it through `id world stats`; this design does not depend on the separate Prometheus endpoint/tracing remainder from #553. Establish repeatable 32/256/320-member and many-worlds runs on named host classes.
2. **[#19836](https://github.com/developing-today/code/issues/19836) — byte-aware checkpoint scheduling; task 27519.** Add the soft byte trigger alongside the existing event trigger, record checkpoint skip/failure reasons, and prove replay equality, hard-cap behavior, and atomic recovery on both successful and failed compaction. Select the default soft target from the measured memory/latency matrix; do not change the 64 MiB hard cap.
3. **[#19837](https://github.com/developing-today/code/issues/19837) — pressure and degradation controller; task 27520.** Use the sustained hotness signals plus #19835 host/session budgets to apply the four explicit states (healthy, warning, critical, refusing new work). Implement the presence, history, and guest-admission rungs with bounded queues, backpressure, explicit cursors/errors, and no silent data loss. Keep the selected per-world policy stable across hosted and peer-to-peer surfaces. This child is blocked by #19835 until the shared metrics interface lands.

The capacity-metrics slice is a hard prerequisite for the pressure controller. The checkpoint slice can proceed independently: `FileJournal` already tracks its byte length, and `WorldMetrics` already records checkpoint duration. Keep ownership separate: checkpoint work owns `world/core.rs`/`world_store.rs`; the controller owns its new policy module and actor admission path. #8239 remains a related performance input, not a blocker to measuring or enforcing the existing durability contract.

## Open questions and assigned evidence

- The safe soft checkpoint byte target is unresolved until the 32/64 MiB, checkpoint-size and RSS-spike matrix is measured on the reference laptop and one server-class host. The implementation issue must record the threshold, machine class, sample count, restore equality, and worst observed peak before enabling it by default.
- The safe host-wide append and fan-out budgets are unresolved until the new aggregate/backlog metrics exist. No production limit above the current 256 participants is selected in this record.
- The first overload-controller pass must demonstrate that presence coalescing never removes a membership/authorization transition and that history/guest-work refusals are explicit and resumable. A later amendment is needed if that oracle cannot hold for one of the current transports.

## Verified when

- The 1x, 10x, and 100x workloads record machine class, aggregate and per-world append rate, p95/p99 latency, journal bytes, checkpoint cost/peak RSS, fan-out backlog, and explicit capacity walls.
- Replaying a journal before and after a successful checkpoint produces the same restored state and authorized presence; an injected checkpoint failure preserves the prior journal and never acknowledges an uncommitted event.
- Under sustained overload, the reported pressure state matches its metrics window; every degraded presence/history/guest response follows the ladder above and names the coalescing, cursor, or refusal outcome. The same fixture and policy return the same semantic result on the hosted and peer-to-peer paths.

## Sources

- [#6304 v1 stress design](2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md)
- [#6304 v1 design PR #13090](https://github.com/developing-today/code/pull/13090)
- [#553 host metrics](https://github.com/developing-today/code/issues/553)
- [#557 many-worlds limits](https://github.com/developing-today/code/issues/557)
- [#8239 group-commit batching](https://github.com/developing-today/code/issues/8239)
- [#1067 fair scheduling](https://github.com/developing-today/code/issues/1067)
- `pkgs/id/crates/id-worlds/src/world/metrics.rs`, `world/hotness.rs`, `world/mod.rs`, `world/core.rs`, and `world_store.rs`
- `pkgs/id/benches/baseline.txt` and `pkgs/id/benches/BASELINES.md`
