# F11.8 benchmark baselines — how to re-baseline

Issue #539, slice 2 (issue #1512). Slice 1 (PR #1387) added the
`world_bench` harness in this directory; this file documents the
committed baselines in `baseline.txt` and how to regenerate them.
Slice 3 adds non-blocking CI regression reporting that diffs future
runs against these medians (>20%).

## Reference machine

- Laptop (fleet reference machine): AMD Ryzen 7 7840U w/ Radeon 780M
  Graphics, 16 threads, 123 GB RAM
- OS: Linux 6.18.55, NixOS (SMP PREEMPT_DYNAMIC)
- Toolchain: rustc 1.98.1, cargo 1.98.0 (release / `bench` profile)
- Code state: taken on branch `queue/1559-1512-bench-baselines`,
  based on commit `279c9739` (main at the time of the run)

Numbers are only comparable on the same machine class — the fsync
benchmarks in particular measure this machine's storage as much as
the code. The laptop was under shared fleet load (load average ~8)
during the baseline runs; the two full runs below still agreed to
within ~5%, because the medians are dominated by fsync and in-process
work rather than scheduling.

## Baseline run (committed in `baseline.txt`, 2026-10-28)

```text
bench journal_append_fsync unit=us_per_append median=5180.353 min=5128.725 reps=5
bench checkpoint_compaction unit=us_per_compact median=10971.985 min=10683.191 reps=5
bench guest_replay unit=us_per_event median=0.170 min=0.145 reps=5
bench session_fanout unit=us_per_delivery median=1.437 min=1.383 reps=5
```

## Reproducibility check (independent second full run, same machine)

```text
bench journal_append_fsync unit=us_per_append median=5195.900 min=5149.424 reps=5
bench checkpoint_compaction unit=us_per_compact median=10804.895 min=10723.657 reps=5
bench guest_replay unit=us_per_event median=0.149 min=0.145 reps=5
bench session_fanout unit=us_per_delivery median=1.519 min=1.435 reps=5
```

## How to regenerate

From `pkgs/id/` on the reference machine:

```sh
just bench            # = cargo bench --bench world_bench
# or, offline against a warm cargo cache:
nix develop . --command cargo bench --locked --offline --bench world_bench
```

This runs the full-size workloads (10,000 events replay; 2,000-entry
journals; 32 fan-out clients x 100 rounds; 5 reps each) and prints one
`bench <name> unit=<unit> median=<value> min=<value> reps=<n>` line
per benchmark. To re-baseline: replace the four `bench` lines in
`baseline.txt`, update the machine/date header there and the runs
above, and say why in the commit message (hardware change, deliberate
performance change, or harness change). A harness change that
alters a benchmark's `unit=` is a re-baseline event too: until
`baseline.txt` is updated, `id-bench-compare.sh` reports that
benchmark as incomparable (unit changed) with no percent and no
verdict, rather than comparing medians across units (#1619).
`--quick` shrinks every
workload to a smoke size — never commit `--quick` numbers as
baselines.

## Harness fix included with these baselines

The full-size `session_fanout` workload as shipped in slice 1 could
never complete: it sent all 100 rounds from one participant, and the
per-participant chat rate limit (50 messages per 10 s window,
`CHAT_RATE_BURST` in `crates/id-worlds/src/world/mod.rs`) refused round 51 with
`chat rate exceeded; try again later`. The benchmark now rotates
across four senders (25 rounds each), which stays under the burst
cap while measuring the same delivery path. No production code
changed.

## CI regression reporting (slice 3, #1513)

The `id bench` workflow (`.github/workflows/id-bench.yml`) runs the
full-size workloads on a nightly schedule (`17 7 * * *`, 07:17 UTC) and
on manual `workflow_dispatch` (no push or PR trigger; see
`.github/ci-policy.md` and `doc/fleet-schedule-registry.md` Surface 4),
then diffs the medians against `baseline.txt` with
`.github/scripts/id-bench-compare.sh`. Any benchmark more than 20%
slower than baseline is named, with its percentage, in the job
summary and the uploaded `bench-output` artifact.

The reporting is deliberately non-blocking: it is a separate workflow
from the required `nix flake check` gate, and the compare script
always exits 0. The threshold is adjustable via the
`BENCH_REGRESSION_THRESHOLD_PCT` environment variable in the compare
step. Remember the caveat above: baselines were taken on the laptop
above, CI runners are a different machine class — a flag is a prompt
to investigate (ideally by re-running on the reference machine), not
proof of a regression.

## Correction — guest_replay baseline (2026-10-30, #1403)

The slice-2 `guest_replay` line above (median=0.146) was measured with a
harness whose guest saw **zero** events: the journal was built from
committed _chat_ events, and `WorldCore::restore` applies committed chat
to core state directly — only committed _input_ (and journal system)
events are put in `RestoredWorld.replay`. The old number was therefore
restore-only time divided by N, mislabeled as guest replay.

The harness now builds the journal from committed input events and
asserts the counting guest saw exactly N events before recording a
sample; an empty or short replay fails the bench run. The assertion was
verified against the old workload first: with only the assertion added,
the chat-based journal fails with `guest replay saw 0 of 200 committed
events`. `WorldCore::restore` semantics are unchanged — no production
code was touched.

New line, full-size workload (10,000 events, 5 reps) on the reference
laptop above, 2026-10-30:

```text
bench guest_replay unit=us_per_event median=0.170 min=0.145 reps=5
```

A second full run the same evening agreed on the median exactly
(median=0.170, min=0.134). The other three baselines are unchanged.

## Many-worlds scale measurement (#557, F11.8 remainder)

The `many_worlds` workload creates 1,000 durable idle worlds plus 100
simultaneously leased active worlds, then submits 20 accepted counter inputs
per active world per second for 10 seconds (20,000 commands). It records
per-command p50/p95/p99 from scheduled submission through acknowledgement. The
benchmark also records wake lateness (scheduled deadline to the Tokio task
starting the input call) and input/ack duration (input call start to its
acknowledgement). These component distributions are diagnostic: their
percentiles must not be added to estimate an end-to-end percentile. The active
worlds use the checked-in `roc-counter` guest. After the timed load, one
extra input per active world triggers its due checkpoint; these trigger inputs
are excluded from latency percentiles. The benchmark then evicts all 100 active
worlds, verifies each journal has a recent checkpoint, reopens the worlds
through `WorldHub`, and asserts the acknowledged sequence and records match.
`--quick` is a smoke
configuration only; its output is never a baseline. Per-world event phases are
staggered within each 50 ms interval to avoid an artificial all-world burst.

Reference measurement (2026-11-02; rustc 1.99.0, cargo 1.99.0; AMD Ryzen 7
7840U, 16 threads, Linux 6.18.55, NixOS):

```text
bench many_worlds unit=ms_per_command median=1076.753 min=6.368 reps=1 p50_ms=1076.753 p95_ms=4547.595 p99_ms=5650.792 target_p99_ms=50 target_met=false idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=13.132 completed_events_per_second=1523.1 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

The checkpoint/reopen assertions passed for all 100 active worlds: each had a
checkpoint, was evicted, and reopened with the same sequence and records. The
latency target did **not** pass: p99 was 5,650.792 ms versus the 50 ms target,
and end-to-end acknowledgements averaged 1,523.1/s versus the scheduled
2,000/s. This result is recorded rather than reported as acceptance; #557's
latency criterion remains open for follow-up. The matching measurement is
appended to `baseline.txt`; the four existing F11.8 baselines above are
unchanged.

Re-measurement (2026-11-14; rustc 1.99.0, cargo 1.99.0; AMD Ryzen 7
7840U, 16 threads, Linux 6.18.60, NixOS; the laptop was under shared
fleet load during the run), at `main` a824f622ae, after the #8316
restore fix (PR #9995) unblocked a clean run:

```text
bench many_worlds unit=ms_per_command median=1065.462 min=4.841 reps=1 p50_ms=1065.462 p95_ms=3602.663 p99_ms=4549.272 target_p99_ms=50 target_met=false idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=12.784 completed_events_per_second=1564.5 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

The checkpoint/reopen assertions passed again for all 100 active
worlds (checkpoints=100, evicted=100, reopened=100). The latency
target still did **not** pass: p99 was 4,549.272 ms versus the 50 ms
target — an improvement of 1,101.520 ms (−19.5%) against the
2026-11-02 reference above, with completed throughput up slightly
(1,564.5/s versus 1,523.1/s) — but queueing behind per-append
fdatasync still dominates, exactly as the #7064 profiling recorded
(journal_append_fsync this run: median 5,443.164 us, in line with the
5,180 us reference). The remaining gap is the group-commit work,
split to #8239 (journal `append_batch` + actor-side drain), which is
the next phase; #557 stays open until a recorded run shows
target_met=true. The matching measurement is appended to
`baseline.txt` under its own dated comment; the 2026-11-02 line is
unchanged.

## #557 p99 profile and fix campaign (2026-11-22, Muse sandbox)

Machine class: `sandbox` — a Muse sandbox VM, 4 visible CPUs under a
~1.5-core cgroup quota, ~6 GiB RAM, btrfs on a virtual block device,
shared with other build load. The harness writes world roots under
`TMPDIR`; these runs set `TMPDIR` to a directory on the btrfs home
volume because this sandbox's `/tmp` is a 512 MiB tmpfs where fsync
is free and the numbers would be meaningless. Sandbox numbers are
this machine's own and are not comparable to the reference laptop's
5,650.792 ms — what transfers is the cost breakdown and the
before/after chain, all measured on this machine with the same
profiler and configuration. `baseline.txt` / `baseline.jsonl` are
unchanged: they carry the reference machine class.

The profiler is the harness itself (commit `3e2607ac1`):
`ManyWorldsConfig::full()` accepts `ID_BENCH_MW_IDLE_WORLDS`,
`ID_BENCH_MW_ACTIVE_WORLDS`, `ID_BENCH_MW_EVENTS_PER_SECOND`, and
`ID_BENCH_MW_DURATION_SECS` (defaults are the committed full size; later
slices also added `ID_BENCH_MW_MAX_OPEN_WORLDS`, `ID_BENCH_MW_MAX_SESSIONS`,
`ID_BENCH_MW_GUEST_BURN_CONCURRENCY`, and `ID_BENCH_MW_JOURNAL_ACK_MODE` in
`benches/world_bench.rs` and `src/bench_ack_mode.rs`),
and every `many_worlds` run now prints a `profile many_worlds ...`
line aggregating the active worlds' actor metrics — journal-append
and command latency histograms merged across worlds (exact means,
bucket-upper-bound percentiles), deepest actor queue depth, and
checkpoints completed during the load. Producing command:

```sh
cd pkgs/id
cargo bench --bench world_bench --no-run
TMPDIR=<btrfs dir> ./target/release/deps/world_bench-* --only many_worlds
```

Baseline (origin/main `0e82202a3` plus the profiler commit), full
configuration — 1,000 idle / 100 active, 20 events/s, 10 s,
20,000 commands:

```text
profile many_worlds journal_appends=20200 journal_append_mean_us=46457 journal_append_p50_us=50000 journal_append_p95_us=250000 journal_append_p99_us=250000 commands=20300 command_mean_us=46304 command_p50_us=50000 command_p95_us=250000 command_p99_us=250000 queue_depth_max=0 checkpoints_during_load=0
bench many_worlds unit=ms_per_command median=109337.796 min=22.150 reps=1 p50_ms=109337.796 p95_ms=211954.226 p99_ms=220672.952 target_p99_ms=50 target_met=false idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=232.518 completed_events_per_second=86.0 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

Top three costs, as shares of the 220,672.952 ms p99:

1. **Tokio worker parking on the blocking journal rendezvous —
   ~99.9% of p99 (the backlog multiplier).** `JournalWriter::append`
   waited on a std mpsc rendezvous while the writer thread wrote and
   fsynced; world actors are `tokio::spawn` tasks, so each append
   parked one shared runtime worker for the whole sync. With W
   workers the hub caps at W appends per sync latency: measured
   throughput 86.0/s against the ceiling 4 / 46.5 ms ≈ 87/s, while
   the offered load is 2,000/s. Per-command deadline lateness is
   therefore almost entirely backlog behind that ceiling — in-actor
   service time is only ~46 ms of the 220,673 ms p99.
2. **Per-command `sync_data` on the journal writer thread — 46.5 ms
   mean at load, ~100% of command service time** (command mean
   46.3 ms vs journal-append mean 46.5 ms; the guest update,
   `wants()`, serialization, and channel hops are inside the noise).
   It is the S in cost 1's ceiling and the floor under service time:
   a lone append+sync costs ~42 ms on this storage even at 4 active
   worlds (quick profile: `journal_append_mean_us=41713`).
3. **Group commit never engages — appends per sync stays 1.0.**
   `queue_depth_max=0`: at every actor dequeue the queue was empty,
   so the #8239 actor-side drain (`handle_input_batch` /
   `append_batch`) never has a batch to coalesce. With one
   sequential producer per world the next input cannot exist until
   the current one is acknowledged, so no amortization of cost 2 is
   possible from inside one world; coalescing would have to happen
   across worlds, at the device.

Fix 1 (commit `e55fe23a1`) — cost 1: `recv_writer_reply` runs the
rendezvous wait under `tokio::task::block_in_place` on multi-thread
runtimes, so the runtime replaces the parked worker; everywhere
else the wait is direct. No durability or ordering change. Same
profiler, same configuration:

```text
profile many_worlds journal_appends=20200 journal_append_mean_us=50473 journal_append_p50_us=250000 journal_append_p95_us=250000 journal_append_p99_us=250000 commands=20300 command_mean_us=50268 command_p50_us=50000 command_p95_us=250000 command_p99_us=250000 queue_depth_max=0 checkpoints_during_load=0
bench many_worlds unit=ms_per_command median=544.287 min=10.655 reps=1 p50_ms=544.287 p95_ms=768.054 p99_ms=842.887 target_p99_ms=50 target_met=false idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.891 completed_events_per_second=1836.3 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

p99 220,672.952 → 842.887 ms; throughput 86.0 → 1,836.3/s. The
ceiling is gone. Tests on this commit: `cargo test -p id-worlds
--lib` — 830 passed, 39 failed; every failure is an iroh `*_net`
connect timeout in this sandbox and fails identically on unmodified
origin/main (spot-checked 3/3); the journal, actor, hub, and
session suites pass.

Fix 2 (evaluated, rejected in this venue) — costs 2/3: cross-world
group commit, one `syncfs` per coalesced batch (2 ms window, 512
cap) from a per-filesystem coordinator in `crates/id-worlds/src/world_store.rs`, with
per-append `sync_data` fallback. At quick size the journal-append
mean regressed 41.7 ms → 147.4 ms and the run failed in the
checkpoint phase (`world is unavailable`): on this sandbox a
`syncfs` flushes the entire shared filesystem — build artifacts
included — so the shared flush costs more than the per-file syncs
it replaces. The experiment was rejected on the quick measurement
without a full run and is not committed. It also identifies the
production caveat: `syncfs` cost scales with total filesystem
dirt, not journal dirt, so this design only pays on a filesystem
dedicated to world data.

Residual: p99 = 842.887 ms in this venue, target not met here. The
remaining latency is cost 2's tail at ~92% of the service ceiling:
append mean 50.5 ms against a 50 ms per-world tick puts the system
at saturation, where p99 is set by service-time variance, and no
clean code change lowers the mean — the venue's lone fdatasync is
~42 ms, already most of the 50 ms budget before any queueing. The
next step is therefore a measurement on hardware whose sync
latency leaves headroom, not another sandbox iteration: on the
reference laptop (lone append 5.2 ms) fix 1 alone moves the worker
ceiling from ~3,077/s to the device limit and per-world service to
the ~6 ms class, which is the regime where a sub-50 ms p99 is
decidable. #557 stays open until a recorded run — on any machine
class — shows `target_met=true`.
Latency-profile measurement (2026-11-22; rustc 1.99.0, cargo 1.99.0; AMD
Ryzen 7 7840U, 16 threads, Linux 6.18.60, NixOS; shared fleet build
activity, build-lock slot 1/2). Command, from `pkgs/id/`:

```sh
~/tools/fleet-build-lock cargo bench --bench world_bench -- --only many_worlds
```

```text
bench many_worlds unit=ms_per_command median=885.541 min=5.341 reps=1 p50_ms=885.541 p95_ms=4760.759 p99_ms=6142.516 wake_p50_ms=829.994 wake_p95_ms=4710.759 wake_p99_ms=6092.517 input_ack_p50_ms=10.283 input_ack_p95_ms=194.474 input_ack_p99_ms=379.032 target_p99_ms=50 target_met=false idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=12.941 completed_events_per_second=1545.5 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

All 20,000 scheduled commands completed and the 100 checkpoint, eviction,
and reopen assertions passed. The measured end-to-end p99 was 6,142.516 ms;
wake-lateness p99 was 6,092.517 ms, while input/ack p99 was 379.032 ms.
This run therefore locates most of its observed tail before the input call
begins, in late task wake-up. Since the laptop was under shared build load,
this is a diagnostic profile rather than a clean comparison against the
2026-11-14 baseline; it does not establish the unloaded scheduler behavior.
The component p99s are not additive. The latency target remains unmet and
#557 stays open for follow-up. The matching line is appended to `baseline.txt`.

Post-fix measurement (2026-11-22; same laptop, same command, main
`44bdc15460` including the #12499 worker-parking fix, commit
`e55fe23a1`; checkout `/home/user/code-557-run` on the laptop, log
`~/bench557.log` there). The laptop was under heavy shared load for
the whole run (load average ~12–19; a concurrent workspace
check+test gate job held build-lock slot 2/2), comparable to or
heavier than the pre-fix entry above:

```text
bench many_worlds unit=ms_per_command median=20.125 min=7.513 reps=1 p50_ms=20.125 p95_ms=344.831 p99_ms=426.224 wake_p50_ms=1.113 wake_p95_ms=294.831 wake_p99_ms=376.226 input_ack_p50_ms=18.892 input_ack_p95_ms=77.141 input_ack_p99_ms=115.335 target_p99_ms=50 target_met=false idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.015 completed_events_per_second=1997.0 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

Against the pre-fix entry: p50 885.541 → 20.125 ms, p99 6,142.516 →
426.224 ms, wake_p99 6,092.517 → 376.226 ms, completed 1,545.5 →
1,997.0/s of 2,000 offered (no backlog; load elapsed 10.015 s for a
10 s load). The fix removed the cost the profile named: the
wake-lateness tail collapsed ~16×. The 50 ms target is still not
met (`target_met=false`): the residual p99 is still wake-dominated
(376 of 426 ms) with input_ack_p99 at 115.335 ms, plausibly
load-inflated but not proven so by a single loaded run. The clean
next data point is an unloaded re-run of the same command; #557
stays open for it. The matching line is appended to `baseline.txt`.

## Fuel-spin isolation measurement (#1067, F12.10 exit criterion)

The `fuel_spin_isolation` workload measures one victim counter world
accepting inputs at 100 commands/s in two 3-second phases (300 scheduled
inputs each): first calm, then while hostile Wasm worlds spin. Each
hostile world runs a guest whose update loops until its fuel budget
(20,000,000 per spin) is exhausted and traps; a trapping call poisons
the instance, so every spin runs in a freshly instantiated world, and
the harness asserts that every spin ended in fuel exhaustion. Samples
are deadline-to-acknowledgement latencies, so a late acknowledgement
stays in the sample. `--quick` is a smoke configuration only (750 ms
phases, at most 4 spinners); its output is never a baseline - it passed
on 2026-11-10 with 75/75 samples in both phases and 556 exhausted
spins.

Reference measurement (2026-11-10; rustc 1.99.0, cargo 1.99.0; AMD
Ryzen 7 7840U, 16 threads, Linux 6.18.60, NixOS; the laptop was under
shared fleet load during the run):

```text
bench fuel_spin_isolation unit=ms_per_command median=2.084 min=0.428 reps=1 victim_p99_ms_calm=3.159 victim_p99_ms_spinning=7.952 ratio=2.517 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=1821 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.116
```

The F12.10 target did **not** pass: with 15 spinners saturating the
remaining worker threads, the victim's p99 rose from 3.159 ms calm to
7.952 ms spinning - a ratio of 2.517 against `target_ratio=1.10`, with
1,821 fuel-exhausted spins observed during the phase and all 300
scheduled victim inputs acknowledged in each phase. This records the
gap the fair-scheduling work in #1067 has to close; the workload
implements no scheduler, quota, or back-pressure, and this result is
recorded rather than reported as acceptance. The matching measurement
is appended to `baseline.txt`; the existing baselines above are
unchanged.

## Fuel-spin isolation profile (#1067, F12.10 slice 1)

The measurement above recorded the gap but not where the spinning
phase's added latency sits. The workload now attributes each phase
(the #1067 slice-1 instrumentation): the victim driver records the
same sample split as `many_worlds` — deadline-to-acknowledgement,
driver wake lateness, input acknowledgement wait — and the bench
differences the victim actor's own journal-append and command
latency histograms across each phase from its metrics snapshots.
Producing command (laptop, reference machine; the bench binary was
built through `~/tools/fleet-build-lock cargo bench --bench
world_bench --no-run` at main `63f9558b9` plus the instrumentation):

```text
./target/release/deps/world_bench-<hash> --only fuel_spin_isolation
```

Fresh gap measurement at unmodified main `63f9558b9` first (same
command, laptop under heavy shared fleet load, load average ~17–30):
victim p99 calm 2.239 ms, spinning 38.168 ms, ratio 17.043,
`target_met=false`, 1,473 spins — the gap is load-sensitive and was
wider under this load than in the 2026-11-10 reference run (2.517);
no profile line exists at base. Two attributed runs with the
instrumentation (load averages ~20–24 and ~16–23):

```text
bench fuel_spin_isolation unit=ms_per_command median=2.992 min=0.222 reps=1 victim_p99_ms_calm=1.894 victim_p99_ms_spinning=21.924 ratio=11.575 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=1059 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.139
profile fuel_spin_isolation calm_wake_p99_ms=1.795 calm_input_ack_p99_ms=0.201 spinning_wake_p99_ms=18.929 spinning_input_ack_p99_ms=5.086 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=55 calm_command_p99_us=100 spinning_command_mean_us=130 spinning_command_p99_us=2000 victim_queue_depth_max=0 victim_checkpoints=0
bench fuel_spin_isolation unit=ms_per_command median=2.470 min=0.273 reps=1 victim_p99_ms_calm=1.904 victim_p99_ms_spinning=13.114 ratio=6.888 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=1822 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.042 spinning_elapsed_secs=3.116
profile fuel_spin_isolation calm_wake_p99_ms=1.822 calm_input_ack_p99_ms=0.179 spinning_wake_p99_ms=13.092 spinning_input_ack_p99_ms=4.007 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=48 calm_command_p99_us=500 spinning_command_mean_us=64 spinning_command_p99_us=500 victim_queue_depth_max=0 victim_checkpoints=0
```

Where the spinning phase's victim p99 goes (component percentiles
are diagnostic and do not add to the combined percentile, as with
`many_worlds`):

1. **Driver wake lateness — essentially the whole tail.** Spinning
   wake p99 was 18.929 ms of a 21.924 ms end-to-end p99 in run 1
   (~86%) and 13.092 ms of 13.114 ms in run 2 (~100%): the task
   submitting the victim's inputs cannot get a runtime worker to
   make the call. The 15 spinners run synchronous, fuel-limited
   guest calls on the shared multi-thread runtime, so every worker
   is occupied for the length of each burn.
2. **Input acknowledgement wait — second, same cause.** Spinning
   ack p99 rose from ~0.2 ms calm to 5.086 / 4.007 ms: the victim's
   actor task is itself a task on the same starved runtime, so it
   is polled late even though its work is nearly free.
3. **The victim's own service — negligible.** Its actor command
   latency averaged 55 µs calm vs 130 / 64 µs spinning (bucketed
   p99 at most 2,000 µs), its queue depth never exceeded 0, and it
   recorded no journal appends in either phase (the bench victim
   runs without a journal store), so none of the gap is journal or
   storage service.

This is the #557 disease in a second form: there, actor tasks
_parked_ workers on a blocking journal wait (fixed by
`block_in_place`, #12499); here, guest execution _burns_ workers
with CPU-bound synchronous calls, so the remedy is placement, not
unparking — guest calls must run where they cannot starve the
runtime (dedicated execution threads or a bounded blocking pool),
and bounding how many guests burn concurrently is the first piece
of the fair scheduler itself. Next slice, in the form the profile
supports: after that PR, the same command's profile line shows the
spinning wake p99 within ~2× of the calm wake p99 at the same load,
with the `many_worlds` numbers re-measured for regressions. The
first run's bench and profile lines are appended to `baseline.txt`;
the 2026-11-10 reference line is unchanged (the ratios above were
taken under heavier load and are not comparable to it).

### Post-#12571 check: the placement fix measured on the reference machine

While this slice was in flight, the placement fix the profile names
landed separately as #12571 (guest calls run under
`tokio::task::block_in_place`, `run_guest_call` in `crates/id-worlds/src/sandbox.rs`),
merged explicitly "awaiting reference-machine bench", and the
CI-runner section below records that the 4-vCPU runner venue cannot
decide it. This branch merged main forward, so the same instrumented
bench now measures the fix on the reference machine. Two
back-to-back pre/post pairs at light ambient load (load average
~3–10 and falling, same command, full profile; pre = this
instrumentation at `63f9558b9`, post = the merged tree):

```text
bench fuel_spin_isolation unit=ms_per_command median=1.952 min=0.177 reps=1 victim_p99_ms_calm=1.504 victim_p99_ms_spinning=9.100 ratio=6.049 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=2227 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.109
profile fuel_spin_isolation calm_wake_p99_ms=1.396 calm_input_ack_p99_ms=0.151 spinning_wake_p99_ms=6.546 spinning_input_ack_p99_ms=3.963 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=39 calm_command_p99_us=100 spinning_command_mean_us=67 spinning_command_p99_us=2000 victim_queue_depth_max=0 victim_checkpoints=0
bench fuel_spin_isolation unit=ms_per_command median=2.771 min=0.482 reps=1 victim_p99_ms_calm=2.157 victim_p99_ms_spinning=14.725 ratio=6.826 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=2222 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.112
profile fuel_spin_isolation calm_wake_p99_ms=2.065 calm_input_ack_p99_ms=0.188 spinning_wake_p99_ms=5.931 spinning_input_ack_p99_ms=12.983 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=53 calm_command_p99_us=500 spinning_command_mean_us=1651 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0
bench fuel_spin_isolation unit=ms_per_command median=2.394 min=0.429 reps=1 victim_p99_ms_calm=1.695 victim_p99_ms_spinning=11.377 ratio=6.711 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=1315 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.119
profile fuel_spin_isolation calm_wake_p99_ms=1.587 calm_input_ack_p99_ms=0.357 spinning_wake_p99_ms=9.292 spinning_input_ack_p99_ms=6.456 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=53 calm_command_p99_us=100 spinning_command_mean_us=103 spinning_command_p99_us=2000 victim_queue_depth_max=0 victim_checkpoints=0
bench fuel_spin_isolation unit=ms_per_command median=4.077 min=1.073 reps=1 victim_p99_ms_calm=3.913 victim_p99_ms_spinning=23.811 ratio=6.085 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=2132 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.108
profile fuel_spin_isolation calm_wake_p99_ms=2.356 calm_input_ack_p99_ms=1.756 spinning_wake_p99_ms=14.086 spinning_input_ack_p99_ms=17.242 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=118 calm_command_p99_us=2000 spinning_command_mean_us=2191 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0
```

Verdict: **the placement fix does not move the ratio on the
reference machine, and it taxes the victim's own calls.** Ratios
are indistinguishable (pre 6.049 / 6.711, post 6.826 / 6.085), the
wake tail persists both ways, and the ack p99 worsens post-fix
(3.963 / 6.456 → 12.983 / 17.242 ms) because the victim's own guest
calls now pay the blocking-context round trip under core
saturation: victim command mean in the spinning phase rose from
67 / 103 µs pre-fix to 1,651 / 2,191 µs post-fix (~20×), its
bucketed p99 from 2,000 to 50,000 µs, in both pairs. Placement
cannot create CPU — 15 burns still saturate 16 cores, now from
blocking threads — and per-call `block_in_place` charges every
world, victim included, for the migration. The lever the profile
now supports is admission: bound how many guest calls burn
concurrently (with the bound charged per world/account, which is
also the quota hook), so cores remain for everyone else. Next
slice in that form: after that PR, the same command's profile line
shows the spinning ratio below 2 at comparable load, with the
victim's spinning command mean back at its pre-#12571 level. The
first pair's lines are appended to `baseline.txt`.

### Admission check: the guest-burn budget on the reference machine (2026-11-22, #1067 slice 2)

Slice 2 is the admission lever the verdict above names: a
process-wide guest burn budget (`guest_burn` in id-worlds) bounds
concurrent synchronous guest calls — default
`available_parallelism − 2`, settable via
`RuntimeLimits.guest_burn_concurrency` / the
`--world-guest-burn-concurrency` CLI flag — charged per world
(the charge key is the world id for store-opened worlds), with
grants past the bound queued and ordered by least attained
service (settled fuel, exponentially decayed), never refused.
Design: `doc/2026-11-22_design_id1067-admission.md`. The profile
line now ends with the budget's counters (bound, in-flight
high-water mark, the victim key's admissions and waits), and
`ID_BENCH_GUEST_BURN_CONCURRENCY` runs the workload on a
dedicated budget of a chosen size for sizing experiments.

Interleaved pre/post in one session on the reference machine
(pre = main `9794191ad9` bench tree, identical to base
`666424e1c` for the bench/sandbox files; post = `525114af9`),
under shared fleet load (1-minute load ~2.1–3.8 at run starts,
5-minute ~6 — heavier than the #12571 pairs' regime; the calm
p99s of 2.0–2.5 ms show the ambient contention):

```text
bench fuel_spin_isolation unit=ms_per_command median=3.344 min=0.557 reps=1 victim_p99_ms_calm=2.463 victim_p99_ms_spinning=9.571 ratio=3.886 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=2409 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.108
profile fuel_spin_isolation calm_wake_p99_ms=1.859 calm_input_ack_p99_ms=0.302 spinning_wake_p99_ms=3.578 spinning_input_ack_p99_ms=8.310 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=71 calm_command_p99_us=500 spinning_command_mean_us=1980 spinning_command_p99_us=10000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1805 victim_burn_waits=613
bench fuel_spin_isolation unit=ms_per_command median=3.421 min=1.061 reps=1 victim_p99_ms_calm=2.417 victim_p99_ms_spinning=11.420 ratio=4.725 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=2505 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.105
profile fuel_spin_isolation calm_wake_p99_ms=2.264 calm_input_ack_p99_ms=0.309 spinning_wake_p99_ms=4.428 spinning_input_ack_p99_ms=9.902 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=70 calm_command_p99_us=500 spinning_command_mean_us=1570 spinning_command_p99_us=10000 victim_queue_depth_max=0 victim_checkpoints=0
bench fuel_spin_isolation unit=ms_per_command median=2.621 min=0.780 reps=1 victim_p99_ms_calm=2.152 victim_p99_ms_spinning=8.182 ratio=3.801 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=2525 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.104
profile fuel_spin_isolation calm_wake_p99_ms=2.000 calm_input_ack_p99_ms=0.298 spinning_wake_p99_ms=3.430 spinning_input_ack_p99_ms=6.273 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=75 calm_command_p99_us=500 spinning_command_mean_us=1403 spinning_command_p99_us=10000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1805 victim_burn_waits=727
```

Verdict: **admission engages and helps, but the slice's exit
shape is not met — `target_met=false` stands.** The counters
prove the bound is the active constraint
(`guest_burn_in_flight_max` equals the bound in every post run),
spinner throughput at the default bound is barely dented (spins
2,409 / 2,525 post vs 2,505 pre), and at matched load the ratio
improves (4.725 pre → 3.886 / 3.801 post), as do the spinning
wake p99 (4.428 → 3.578 / 3.430 ms) and ack p99 (9.902 → 8.310 /
6.273 ms). But the ratio stays well above 2, and the victim's
spinning command mean (~1.4–2.0 ms) does not return to its
pre-#12571 level (tens of µs) at any bound tried: a sizing sweep
in the same conditions (bounds 8 / 10 / 14, via
`ID_BENCH_GUEST_BURN_CONCURRENCY`) moved the ratio (best 3.071
at bound 10 in one set, 5.832 in another — the ranking flips
between sets) but never the command mean (1,783–2,637 µs across
all bounds), and the victim's waits rise as the bound falls
(613 of 1,805 admissions at bound 14; 900 — every spinning-phase
call — at bounds 8 and 10). The mean is therefore not
permit-wait-bound and not burn-bound: what remains is the
runtime/scheduler contention around the burn path — ~800 world
spawn/shutdown cycles per second of task and syscall churn on
the same runtime, the `block_in_place` round trip each call
pays, and this venue's ambient fleet load — which admission by
construction does not govern. That is the hub-scheduler /
executor territory the issue still lists as remaining, and the
next measurement should separate spawn churn from burn (a
profile variant with persistent spinner worlds) before choosing
the lever. The interleaved set above is appended to
`baseline.txt`. Regression spot-check on the same binary:
`many_worlds --quick` still reports `target_met=true` (p99
9.399 ms vs the 50 ms target) — native programs never enter the
admission path.

## Fuel-spin isolation on the CI runner — noise-dominated, no verdict (2026-11-22, #1067)

Machine class: `ci-runner` (GitHub-hosted ubuntu-24.04 via the
fleet-run workflow; 4 visible CPUs, so the full profile runs with
3 spinners). Four runs of the exact full profile (3 s phases,
100 commands/s, 20,000,000 spin fuel), two on `main` (`c9fbfa0`) and
two on the #1067 blocking-context branch (`780ddbe`, guest calls
under `tokio::task::block_in_place`):

```text
bench fuel_spin_isolation unit=ms_per_command victim_p99_ms_calm=1.425 victim_p99_ms_spinning=3.562 ratio=2.500 spins=545 (main, run 45024947483)
bench fuel_spin_isolation unit=ms_per_command victim_p99_ms_calm=2.372 victim_p99_ms_spinning=5.147 ratio=2.170 spins=1591 (branch, run 45024947483)
bench fuel_spin_isolation unit=ms_per_command victim_p99_ms_calm=1.731 victim_p99_ms_spinning=6.693 ratio=3.867 spins=543 (branch, run 45027312468)
bench fuel_spin_isolation unit=ms_per_command victim_p99_ms_calm=1.439 victim_p99_ms_spinning=83.794 ratio=58.228 spins=525 (main, run 45027312468)
```

Identical code on this venue produced ratios of 2.500 and 58.228 —
the spinning-phase p99 over 300 samples on shared 4-vCPU runners is
dominated by neighbour noise, and the calm p99 varies by ~65%
between legs. This venue and profile therefore cannot decide
whether a change moves the ratio; a before/after pair has to run on
the reference machine class above (16 threads, 15 spinners), where
the 2.517 baseline was recorded. These lines are recorded so the
next #1067 worker does not spend runner time re-learning it; they
are not a baseline and nothing here is appended to `baseline.txt`.

## Benchmark matrix results bundle (#5896)

The four loadgen-core workloads (`journal_append_fsync`,
`checkpoint_compaction`, `guest_replay`, `session_fanout`) also emit
the per-interface benchmark matrix specified by the decision record
on #5896. Every run of `world_bench` that executes at least one of
them writes a `results.jsonl` bundle (path from `ID_BENCH_RESULTS`,
default `./results.jsonl` in the working directory):

- a **manifest record**: `schema_version`, `run_id`, `git_sha`
  (`ID_BENCH_GIT_SHA` / `GITHUB_SHA`), `started_at_utc`,
  `machine_class`, OS/arch, CPU threads, toolchain
  (`ID_BENCH_TOOLCHAIN`), build profile, loadgen generator version
  and seed;
- one **cell record** per planned (workload × interface ×
  configuration) tuple. Interfaces are `in_process` (the surface this
  harness measures) and the shell-contract transports `iroh`,
  `websocket`, `ssh-exec`; the configuration is #5894's
  `standard-default`, with the scale (`S1` for full runs, `smoke`
  for `--quick`) recorded as provenance. One extra configuration
  exists: `session_roundtrip`'s `iroh` interface is also recorded
  as `standard-relay-local`, the same session through an in-process
  local relay with IP transports cleared (#18619). A cell with no adapter in
  this harness is `unsupported` with a reason — never omitted, never
  zero. A measured cell carries metric entries with metric,
  statistic, unit, value, sample count and the raw samples.

The comparison identity is `(machine_class, workload_id,
interface_id, configuration_id, metric, statistic)`.
`id-bench-compare.sh` compares two bundles by that identity (pass
`.jsonl` files instead of the legacy text files); it never compares
across machine classes, configurations, units, or workload/interface
IDs. The legacy `bench` lines and `baseline.txt` remain the
compatibility view for the `in_process` medians.

Machine classes include #5894's canonical pair: `fleet-laptop` (this
file's reference class; the default when `ID_BENCH_MACHINE_CLASS`
is unset) and `ci-runner` (relative-only; the `id bench` workflow
sets it explicitly). The #13088 feasibility run adds the design-defined
`server-class` for the qualified 100x host; it is a separate comparison
series. The workflow uploads `results.jsonl` with the raw bench output
in the `bench-output` artifact and links it from the job summary, which
is an index, not the record.

`baseline.jsonl` beside this file is the committed fleet-laptop
matrix baseline, produced by the same re-baseline procedure as
`baseline.txt`: a full-size run on the reference machine, committed
with its manifest (run id, commit, date) intact. `--quick` bundles
are smoke evidence only and are never committed as baselines. The
async workloads (`many_worlds`, `fuel_spin_isolation`) are not
matrix cells yet — their pacing is the loadgen record's later
executor steps — and keep their legacy lines above.

## Second-pass review: inline journal write (2026-11-22, sandbox)

A second pass over the event path audited the remaining seams (see
the PR for the full audit). One structural change: `FileJournal` no
longer hands each append to a dedicated writer thread over a channel
and rendezvous on its reply; it owns its `File` and writes inline
under the same `block_in_place` guard as the first fix. The writer
thread's queue was empty at every dequeue by construction — the
journal's only producer is its owning actor, rendezvous-blocked
until the in-flight append is durable — so the hop bought nothing,
and removing it also removes one thread per world. No durability or
ordering change.

Sandbox venue, TMPDIR on btrfs, full size (1,000 idle / 100 active,
20 ev/s, 10 s). The sandbox is shared and its load swung widely
between runs (recorded per run); latency percentiles swung ±2× with
ambient load while the mechanism metric (journal append mean)
stayed in one band. The change is **not measurable in this venue**:
append means overlap across runs, and no run shows a regression
attributable to it. `baseline.txt` is untouched (it carries the
reference machine class).

- Baseline (a968bf0f0), load avg 8.5 at start:
  `journal_append_mean_us=52713`, p50 580.966 ms, p99 1,455.158 ms,
  1,733.8 completed/s.
- Inline write, back-to-back after it, load avg 2.2 at start:
  `journal_append_mean_us=58407`, p50 1,270.688 ms, p99 2,735.997 ms,
  1,549.4 completed/s (a load burst during the load phase; the wake
  percentiles moved while `input_ack_p50` stayed flat at ~63 ms in
  both runs).
- Inline write, earlier run the same day at load avg ~1.4–4.6:
  `journal_append_mean_us=47713`, p50 109.730 ms, p99 1,003.589 ms,
  1,825.6 completed/s.
- Baseline under the day's heaviest contention (load avg ~11–14):
  `journal_append_mean_us=236445`, p99 37,764.450 ms, 411.8
  completed/s — recorded to show the venue's noise band, not as a
  comparison point.

All runs: `queue_depth_max=0`, checkpoints/evicted/reopened
100/100/100.

## Selectable ack modes landed (2026-11-23, no new measurement)

Per Drewry's 2026-11-22 decision on #557, the journal's
acknowledgement is now a selectable mode (`JournalAckMode`):
`sync` (the default — the contract every number above was measured
under, unchanged byte-for-byte), `batched` (one sync per 64 appends;
loss bounded to the unsynced tail) and `async` (no sync on the ack
path; durability at sync points only). Design and tradeoff record:
repo-root `doc/2026-11-23T00-24-00Z_design_journal_ack_modes`.

No performance number is claimed for the relaxed modes here. The
expectation that they cut the ack's sync wait is an inference from
the loaded laptop profile's components (input_ack_p50 18.892 ms vs
journal append mean 25.784 ms, PR #12503's run), not a measurement.
The deciding run for the criterion remains what it was: the
unloaded laptop re-run of the many-worlds harness, still
outstanding; a loaded number is not substituted for it.
`baseline.txt` is untouched.

## First 10x stress run (#13087) — the hub ceiling wall, and an at-cap completion (2026-11-25, ci-runner)

Machine class: `ci-runner` — the fleet-command executor's container on a
GitHub-hosted runner (4 CPUs, AMD EPYC 7763, 15 GB RAM, container overlay
storage; rustc 1.99.1). This is not the reference laptop class:
`baseline.txt` / `baseline.jsonl` are unchanged, and no number here is
comparable to the fleet-laptop rows above. The reference-laptop 10x fleet
run remains outstanding (see the end of this section). Bench binary at
main `fcc1cae304` (branch `felix/13087-10x-stress-limits`, no code
changes). Producing commands, from `pkgs/id/`:

```sh
# tier attempt (run 45598189927):
ID_BENCH_MW_IDLE_WORLDS=10000 ID_BENCH_MW_ACTIVE_WORLDS=1000 \
  cargo bench --bench world_bench -- --only many_worlds
# boundary + at-cap runs (run 45604414422): same, with
# ID_BENCH_MW_ACTIVE_WORLDS=257 and =256
```

**The wall at the tier configuration (measured, 5 of 5 reps).** Every
rep at the full 10x configuration (10,000 idle / 1,000 active) failed in
~25 s with:

```text
Error: server has too many worlds open; try again shortly
```

The bench creates the 10,000 idle worlds (create, drop the lease), then
holds the active worlds' leases concurrently. The hub it builds uses
`HubLimits::default()`, whose `max_open_worlds` is 256
(`crates/id-worlds/src/world_hub.rs`); eviction only frees _unleased_
durable worlds, so the 257th concurrent lease is refused with
`ResolveError::TooManyWorlds`. A confirmation run at 257 active worlds
failed the same way. The wall is a codified code/config limit, not a
host limit — the host was idle at the refusal — and it is filed as
#15056 (tier-sized hub limits for the harness, then re-run). `id serve`
already exposes the same ceiling as the operator setting
`world_max_open`; the bench hardcodes the default.

**The at-cap completion (10,000 idle / 256 active, 1 rep completed).**
At the largest configuration the default hub admits, the run completes
and every verification assertion passes (checkpoints=256, evicted=256,
reopened=256):

```text
profile many_worlds journal_appends=51712 journal_append_mean_us=459 journal_append_p50_us=500 journal_append_p95_us=2000 journal_append_p99_us=2000 commands=51968 command_mean_us=3458439 command_p50_us=18446744073709551615 command_p95_us=18446744073709551615 command_p99_us=18446744073709551615 queue_depth_max=0 checkpoints_during_load=0
bench many_worlds unit=ms_per_command median=211217.200 min=0.309 reps=1 p50_ms=211217.200 p95_ms=942836.565 p99_ms=1007152.602 wake_p50_ms=202953.721 wake_p95_ms=934447.776 wake_p99_ms=999145.115 input_ack_p50_ms=8033.817 input_ack_p95_ms=8410.307 input_ack_p99_ms=8536.673 target_p99_ms=50 target_met=false idle_worlds=10000 active_worlds=256 events_per_second=20 duration_secs=10 commands=51200 load_elapsed_secs=1030.245 completed_events_per_second=49.7 checkpoint_triggers=256 checkpoints=256 evicted=256 reopened=256
```

Reading of this venue's numbers (they describe this 4-core container,
not the platform): the offered load was 5,120 inputs/s; 49.7/s
completed. The journal is not the constraint — 51,712 appends averaged
459 µs. The tail is wake lateness (p99 999,145 ms of a 1,007,153 ms
end-to-end p99): 256 world actors plus their guests and the submission
drivers cannot get the venue's 4 cores, so the 10 s load phase took
1,030 s of wall time to drain. This is the #557 scheduling disease at
10x population on too few cores, recorded as such; it decides nothing
about the laptop class, where the same code at 1x population completes
1,997/s of 2,000 offered. The profile line's command percentiles read
`18446744073709551615` (`u64::MAX`): the actor histogram's overflow
bucket reports `u64::MAX` by design and the printer emits it unmarked —
filed as #15094. The bench line's percentiles are computed from raw
samples and are unaffected. Two further at-cap reps were started; the
second was still running when the dispatch job hit its time limit, so
this section records the one completed rep rather than a median.

What this run settles and what it does not: the 10x tier's first wall
is measured and is the hub's 256 concurrent-lease ceiling (#15056).
The fleet run at the full tier, and any laptop-class 10x number, wait
on that fix and on a reference-laptop run; #13087 stays open for them.

## Fuel-spinning hub lifecycle profile (#1067, 2026-11-26, AMD Ryzen 7 7840U)

Reference host: AMD Ryzen 7 7840U, 8 cores / 16 logical threads, 123 GiB
RAM; `rustc 1.99.1`. This is a local reference-host measurement, not a
CI container result. Both phases used 300 victim samples, 3 seconds,
100 victim commands/s, 15 spinner worlds, fuel admission bound 14 and
20,000,000 fuel per respawn attempt. Command from `pkgs/id/`:

```sh
ID_BENCH_GUEST_BURN_CONCURRENCY=14 cargo bench --bench world_bench -- --only fuel_spin_isolation
ID_BENCH_GUEST_BURN_CONCURRENCY=14 cargo bench --bench world_bench -- --only fuel_spin_persistent
```

The respawn profile (`fuel_spin_isolation`) measured victim p99 at
1.463 ms calm and 40.764 ms under burn (27.859x); its spinner worlds
settled 29.8B fuel. The persistent-world profile measured p99 at
1.976 ms calm and 4.023 ms under burn (2.036x); its spinner worlds
settled 202.2B fuel. Both exceed the 1.10x target. The persistent run
completed 87,142 finite updates versus 1,490 trapped respawn spins.

These are diagnostic, not workload-matched numbers: the persistent
profile settled 6.8x more total fuel in the same phase. They show that
world/guest respawn churn strongly worsens victim latency, while also
showing that keeping guests alive does not meet the latency target by
itself. A follow-up must match the per-world fuel workload and measure
the scheduler's fairness policy before drawing a target verdict. No
existing `baseline.txt` measurement is replaced by these diagnostic
profiles.

## Journal ack modes, one full F11.8 run per mode (2026-11-24, slice #557)

Command per mode (from `pkgs/id/`, via `~/tools/fleet-build-lock`):

```sh
cargo bench --bench world_bench -- --only many_worlds            # sync (default, no env var)
ID_BENCH_MW_JOURNAL_ACK_MODE=batched cargo bench --bench world_bench -- --only many_worlds
ID_BENCH_MW_JOURNAL_ACK_MODE=async cargo bench --bench world_bench -- --only many_worlds
```

Code state: branch `lane/code-i/22182-many-worlds-ack-modes` at
`19ff780de3c` (bench-only selector `ID_BENCH_MW_JOURNAL_ACK_MODE` +
`journal_ack_mode=` result token; no production default or durability
change). Selector unit tests: `cargo test -p id --lib bench_ack_mode`,
4/4 pass. `cargo clippy -p id --all-targets` fails on this venue for
pre-existing reasons (rustc 1.99.0 rmeta vs clippy-driver 1.99.1
E0514 across `id-core`; same failure with an isolated target dir);
no new clippy signal from this slice.

Venue honesty: the laptop was NOT idle — load average 9–13 across
the three runs (shared fleet load). Per-mode conditions are stamped
below. These numbers stand as the first per-mode reference under
load, not the unloaded deciding run the criterion calls for.

- sync (start load avg 12.33; end 11.07):

```text
bench many_worlds unit=ms_per_command median=8.507 min=3.900 reps=1 journal_ack_mode=sync p50_ms=8.507 p95_ms=11.072 p99_ms=12.055 wake_p50_ms=0.782 wake_p95_ms=1.486 wake_p99_ms=1.601 input_ack_p50_ms=7.776 input_ack_p95_ms=10.161 input_ack_p99_ms=11.087 target_p99_ms=50 target_met=true idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.005 completed_events_per_second=1999.1 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

- batched (start load avg 11.07; end 9.24):

```text
bench many_worlds unit=ms_per_command median=1.304 min=0.495 reps=1 journal_ack_mode=batched p50_ms=1.304 p95_ms=2.015 p99_ms=8.220 wake_p50_ms=1.225 wake_p95_ms=1.919 wake_p99_ms=2.027 input_ack_p50_ms=0.064 input_ack_p95_ms=0.103 input_ack_p99_ms=6.940 target_p99_ms=50 target_met=true idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.000 completed_events_per_second=2000.0 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

- async (start load avg 9.24; end 12.93):

```text
bench many_worlds unit=ms_per_command median=1.278 min=0.448 reps=1 journal_ack_mode=async p50_ms=1.278 p95_ms=2.014 p99_ms=3.178 wake_p50_ms=1.198 wake_p95_ms=1.904 wake_p99_ms=2.440 input_ack_p50_ms=0.064 input_ack_p95_ms=0.242 input_ack_p99_ms=1.142 target_p99_ms=50 target_met=true idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.001 completed_events_per_second=1999.8 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100
```

Verdict vs `target_met` (p99 <= 50 ms): all three modes
`target_met=true` under the loaded venue. The relaxed modes cut the
ack wait as expected (input_ack_p50 7.776 ms sync vs 0.064 ms
batched/async); the remaining p99 in batched mode (8.220 ms) is the
per-64 sync tail, in async mode (3.178 ms) scheduling/wake.
`baseline.txt` is untouched — the deciding comparison stays the
unloaded-laptop re-run.

## Post-#15577 fair-scheduler reference run (2026-11-27, loaded host)

The bounded guest scheduler from [PR #15797](https://github.com/developing-today/code/pull/15797) is present at target commit `7acad057ea5909c223fbe5c32d78165bdde1078b`. Fleet built the release bench with `cargo +1.99.1 bench --manifest-path pkgs/id/Cargo.toml --bench world_bench --no-run` in [run 45935701606](https://github.com/dezren39/fleet/actions/runs/45935701606). The downloaded executable SHA-256 is `10179dd8f4106e56e010991838f53a2fb3b04b179aa9b7a4b41c648255b5d377`.

The focused guest-burn test command `cargo +1.99.1 test --manifest-path pkgs/id/Cargo.toml -p id-worlds --lib guest_burn` passed 11 tests in [run 45930673927](https://github.com/dezren39/fleet/actions/runs/45930673927), on main SHA `17d3ef93b3238242cb7a6c646e67218e3c648e8a`. That workflow's subsequent bench command failed due to running `-p id` from the root workspace; the corrected manifest-specific build is run 45935701606.

Host: AMD Ryzen 7 7840U, 16 logical CPUs, NixOS 26.11, Linux 6.18.60. The full workloads used 15 spinner worlds, 3-second calm and spinning phases, and 100 victim commands/s (300 samples in each phase). `--quick` was not used, and `ID_BENCH_GUEST_BURN_CONCURRENCY` was unset (the shared default bound was 14).

Exact invocations, five alternating repetitions each:

```sh
/tmp/15577-world-bench-45935701606/world_bench --only fuel_spin_isolation
/tmp/15577-world-bench-45935701606/world_bench --only fuel_spin_persistent
```

Each process emitted one bench line and one profile line. Spinner throughput below is calculated as `spins / spinning_elapsed_secs` for the isolation workload and `persistent_updates / spinning_elapsed_secs` for the persistent workload. The host was under shared Fleet load throughout: one-, five- and fifteen-minute load averages rose from `11.86 / 10.17 / 11.32` at the first run to `23.22 / 13.73 / 12.47` at the last.

| Workload               | Repetitions | Calm victim p99 (median, range) | Spinning victim p99 (median, range) | Ratio (median, range) | Spinner throughput (median, range) |
| ---------------------- | ----------: | ------------------------------: | ----------------------------------: | --------------------: | ---------------------------------: |
| `fuel_spin_isolation`  |           5 |         7.386 ms (5.083–15.074) |          90.183 ms (48.042–204.215) | 9.556× (5.983–29.957) |        152.4 spins/s (100.5–168.2) |
| `fuel_spin_persistent` |           5 |         8.392 ms (4.759–10.697) |          41.067 ms (35.331–323.569) | 8.212× (4.007–38.556) |      3,994 updates/s (2,610–5,778) |

The result is a repeatable miss in this loaded venue: all ten repetitions reported `target_met=false` against 1.10×. Profiles attribute most of the added tail to runtime wake lateness: isolation spinning wake-p99 median was 80.224 ms versus 4.744 ms calm; persistent spinning wake-p99 median was 31.102 ms versus 4.148 ms calm. The victim queue stayed at depth zero and the victim recorded no journal appends. CPU load increased during the set, so these numbers do not decide the quiet-reference target.

Two one-off admission-sizing probes after the five-run set were also under heavy load and are not target-decision runs: at bound 4, persistent victim p99 was 2.239 ms calm / 17.655 ms spinning (7.886×), 13,163 updates (about 4,246/s), spinning wake-p99 8.616 ms; at bound 1, p99 was 17.200 / 39.443 ms (2.293×), 5,941 updates (about 1,916/s), spinning wake-p99 29.443 ms.

**Decision:** this records a loaded-host ceiling and its wake-lateness attribution on the reference machine; it does not establish the ≤1.10× target under quiet conditions. Next slice: after this PR, run the same five-repetition comparison on the AMD host when the five-minute load average is at most 4 at start, and record whether the target is reachable. If the target still misses, keep the raw profile and decide the next scheduler change from the measured bottleneck.

Raw bench and profile output (grouped by workload; executions alternated isolation then persistent for repetitions 1–5):

```text
bench fuel_spin_isolation unit=ms_per_command median=20.352 min=0.189 reps=1 victim_p99_ms_calm=5.089 victim_p99_ms_spinning=152.463 ratio=29.957 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=468 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.042 spinning_elapsed_secs=3.247
profile fuel_spin_isolation calm_wake_p99_ms=4.393 calm_input_ack_p99_ms=3.386 spinning_wake_p99_ms=142.466 spinning_input_ack_p99_ms=51.210 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=198 calm_command_p99_us=10000 spinning_command_mean_us=6884 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1804 victim_burn_waits=741 spinner_settled_fuel=9360000000
bench fuel_spin_isolation unit=ms_per_command median=37.479 min=0.927 reps=1 victim_p99_ms_calm=8.092 victim_p99_ms_spinning=204.215 ratio=25.238 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=321 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.043 spinning_elapsed_secs=3.193
profile fuel_spin_isolation calm_wake_p99_ms=4.782 calm_input_ack_p99_ms=6.342 spinning_wake_p99_ms=194.216 spinning_input_ack_p99_ms=66.076 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=641 calm_command_p99_us=10000 spinning_command_mean_us=6857 spinning_command_p99_us=250000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1805 victim_burn_waits=752 spinner_settled_fuel=6420000000
bench fuel_spin_isolation unit=ms_per_command median=16.595 min=1.149 reps=1 victim_p99_ms_calm=15.074 victim_p99_ms_spinning=90.183 ratio=5.983 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=485 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.042 spinning_elapsed_secs=3.183
profile fuel_spin_isolation calm_wake_p99_ms=8.007 calm_input_ack_p99_ms=11.885 spinning_wake_p99_ms=80.224 spinning_input_ack_p99_ms=52.126 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=823 calm_command_p99_us=10000 spinning_command_mean_us=6291 spinning_command_p99_us=250000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1804 victim_burn_waits=764 spinner_settled_fuel=9700000000
bench fuel_spin_isolation unit=ms_per_command median=9.097 min=0.903 reps=1 victim_p99_ms_calm=5.083 victim_p99_ms_spinning=48.042 ratio=9.452 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=532 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.162
profile fuel_spin_isolation calm_wake_p99_ms=3.578 calm_input_ack_p99_ms=3.523 spinning_wake_p99_ms=38.090 spinning_input_ack_p99_ms=34.347 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=293 calm_command_p99_us=10000 spinning_command_mean_us=4732 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1805 victim_burn_waits=811 spinner_settled_fuel=10640000000
bench fuel_spin_isolation unit=ms_per_command median=10.808 min=0.655 reps=1 victim_p99_ms_calm=7.386 victim_p99_ms_spinning=70.576 ratio=9.556 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 spins=492 spinners=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.217
profile fuel_spin_isolation calm_wake_p99_ms=4.744 calm_input_ack_p99_ms=6.258 spinning_wake_p99_ms=60.576 spinning_input_ack_p99_ms=38.394 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=447 calm_command_p99_us=10000 spinning_command_mean_us=5324 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1805 victim_burn_waits=785 spinner_settled_fuel=9840000000
bench fuel_spin_persistent unit=ms_per_command median=4.593 min=0.944 reps=1 victim_p99_ms_calm=5.871 victim_p99_ms_spinning=35.331 ratio=6.018 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 persistent_updates=18391 spinner_worlds=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.043 spinning_elapsed_secs=3.183
profile fuel_spin_persistent calm_wake_p99_ms=2.628 calm_input_ack_p99_ms=3.772 spinning_wake_p99_ms=25.332 spinning_input_ack_p99_ms=22.885 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=329 calm_command_p99_us=10000 spinning_command_mean_us=2952 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1805 victim_burn_waits=2 spinner_settled_fuel=42667303910
bench fuel_spin_persistent unit=ms_per_command median=25.414 min=0.485 reps=1 victim_p99_ms_calm=10.697 victim_p99_ms_spinning=211.686 ratio=19.789 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 persistent_updates=9787 spinner_worlds=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.109
profile fuel_spin_persistent calm_wake_p99_ms=3.718 calm_input_ack_p99_ms=8.706 spinning_wake_p99_ms=201.686 spinning_input_ack_p99_ms=57.570 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=550 calm_command_p99_us=10000 spinning_command_mean_us=5795 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=14 victim_burn_admitted=1805 victim_burn_waits=0 spinner_settled_fuel=22705937870
bench fuel_spin_persistent unit=ms_per_command median=7.718 min=0.724 reps=1 victim_p99_ms_calm=10.248 victim_p99_ms_spinning=41.067 ratio=4.007 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 persistent_updates=12450 spinner_worlds=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.042 spinning_elapsed_secs=3.117
profile fuel_spin_persistent calm_wake_p99_ms=6.090 calm_input_ack_p99_ms=5.553 spinning_wake_p99_ms=31.102 spinning_input_ack_p99_ms=28.450 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=544 calm_command_p99_us=10000 spinning_command_mean_us=4409 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=9 victim_burn_admitted=1805 victim_burn_waits=0 spinner_settled_fuel=28884124500
bench fuel_spin_persistent unit=ms_per_command median=3.841 min=0.383 reps=1 victim_p99_ms_calm=4.759 victim_p99_ms_spinning=39.078 ratio=8.212 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 persistent_updates=17840 spinner_worlds=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.041 spinning_elapsed_secs=3.110
profile fuel_spin_persistent calm_wake_p99_ms=4.148 calm_input_ack_p99_ms=2.208 spinning_wake_p99_ms=29.080 spinning_input_ack_p99_ms=23.682 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=173 calm_command_p99_us=2000 spinning_command_mean_us=3059 spinning_command_p99_us=50000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=12 victim_burn_admitted=1805 victim_burn_waits=0 spinner_settled_fuel=41388978400
bench fuel_spin_persistent unit=ms_per_command median=13.080 min=0.645 reps=1 victim_p99_ms_calm=8.392 victim_p99_ms_spinning=323.569 ratio=38.556 target_ratio=1.10 target_met=false calm_samples=300 spinning_samples=300 persistent_updates=8168 spinner_worlds=15 phase_ms=3000 commands_per_second=100 spin_fuel=20000000 calm_elapsed_secs=3.042 spinning_elapsed_secs=3.130
profile fuel_spin_persistent calm_wake_p99_ms=5.046 calm_input_ack_p99_ms=4.172 spinning_wake_p99_ms=313.571 spinning_input_ack_p99_ms=61.371 calm_journal_appends=0 calm_journal_append_mean_us=0 calm_journal_append_p99_us=0 spinning_journal_appends=0 spinning_journal_append_mean_us=0 spinning_journal_append_p99_us=0 calm_command_mean_us=375 calm_command_p99_us=10000 spinning_command_mean_us=6134 spinning_command_p99_us=250000 victim_queue_depth_max=0 victim_checkpoints=0 guest_burn_max_concurrent=14 guest_burn_in_flight_max=9 victim_burn_admitted=1804 victim_burn_waits=0 spinner_settled_fuel=18949841680
```

## #557 many-worlds re-measurement (2026-11-30, fleet runner)

Machine class: `fleet-runner` — a GitHub-hosted fleet-build runner
container (AWS, kernel 7.0.0-1018-aws, Ubuntu 24.04, 4 vCPUs,
rustc 1.99.1), at `main` 392cb0616. World roots under `TMPDIR` on the
container's disk-backed `/tmp`. These numbers are this venue's own
and are not comparable to the reference laptop's: the venue's journal
appends measured a 229 µs mean against the reference's ~5.2 ms
fdatasync median, so its storage is far cheaper to sync. What
transfers is that the full-size configuration now completes at the
offered rate with no queueing collapse on current main.
`baseline.txt` / `baseline.jsonl` are unchanged: they carry the
reference machine class. Producing run: fleet-command
46471868967 (developing-today-forks/fleet), `cargo bench --bench
world_bench --no-run` then the bench binary with `--only many_worlds`,
full configuration — 1,000 idle / 100 active, 20 events/s, 10 s,
20,000 commands:

```text
profile many_worlds journal_appends=20200 journal_append_mean_us=229 journal_append_p50_us=500 journal_append_p95_us=500 journal_append_p99_us=500 commands=20300 command_mean_us=262 command_p50_us=500 command_p95_us=500 command_p99_us=500 queue_depth_max=0 checkpoints_during_load=0
bench many_worlds unit=ms_per_command median=1.170 min=0.335 reps=1 journal_ack_mode=sync p50_ms=1.170 p95_ms=1.903 p99_ms=2.018 wake_p50_ms=0.898 wake_p95_ms=1.621 wake_p99_ms=1.724 input_ack_p50_ms=0.263 input_ack_p95_ms=0.379 input_ack_p99_ms=0.435 target_p99_ms=50 target_met=true idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.001 completed_events_per_second=1999.9 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100 max_open_worlds=256 max_sessions=1024
```

The checkpoint/eviction/reopen assertions passed for all 100 active
worlds (checkpoints=100, evicted=100, reopened=100), throughput met
the full offered rate (1,999.9 of 2,000/s, load_elapsed 10.001 s for
the 10 s schedule — no saturation backlog, against 1,523.1/s in the
2026-11-02 reference run), and the latency target **passed in this
venue**: p99 was 2.018 ms versus the 50 ms target, with wake_p99
1.724 ms — the wake tail that dominated the 2026-11-22 post-fix
record (wake_p99 376.226 ms, p99 426.224 ms) is absent here. This is
the first recorded full-size run with `target_met=true`. Whether it
closes #557's latency criterion or a reference-machine confirmation
run is still wanted is recorded on the issue; the number itself is
this venue's, stated with its machine class like every other
non-reference record in this file.

## #557 reference-laptop confirmation (2026-12-03)

Machine class: reference laptop — Framework Laptop 13, AMD Ryzen 7 7840U
(16 logical CPUs), NixOS 26.11, Linux 6.18.60, rustc 1.99.0 and
cargo 1.99.0. The benchmark's temporary world roots were on the home
volume, not the `/tmp` tmpfs. Before the second full-size run, system
load averages were 1.54 / 2.20 / 3.75 on 16 logical CPUs; five-second
`vmstat` samples showed 68–76% CPU idle, and 95 GiB memory available.
The bench binary was already built and no compiler was running during
either measured run.

The binary was generated from main `3af91617bcfbe3f1a9ef60844b9abc07b2a529aa`
with `~/tools/fleet-build-lock cargo bench --bench world_bench -- --only
many_worlds` from `pkgs/id`. The captured measurement command was run twice
under the same lock:

```sh
TMPDIR=/home/user/bench557-0g4W7F /home/user/tools/fleet-build-lock \
  /home/user/build-cache/broker-pool/id-test-rf38f621c.2/release/deps/world_bench-1075ac5f1a1324da \
  --only many_worlds
```

Each run used the full configuration: 1,000 idle worlds, 100 active
worlds, 20 events/s, 10 seconds, and 20,000 scheduled commands. The
profile and result lines were:

```text
profile many_worlds journal_appends=20200 journal_append_mean_us=7479 journal_append_p50_us=10000 journal_append_p95_us=10000 journal_append_p99_us=50000 commands=20300 command_mean_us=7483 command_p50_us=10000 command_p95_us=10000 command_p99_us=50000 queue_depth_max=0 checkpoints_during_load=0
bench many_worlds unit=ms_per_command median=8.498 min=4.877 reps=1 p50_ms=8.498 p95_ms=10.916 p99_ms=11.601 wake_p50_ms=0.996 wake_p95_ms=1.692 wake_p99_ms=1.794 input_ack_p50_ms=7.684 input_ack_p95_ms=9.955 input_ack_p99_ms=10.278 target_p99_ms=50 target_met=true idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.010 completed_events_per_second=1997.9 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100 max_open_worlds=256 max_sessions=1024
profile many_worlds journal_appends=20200 journal_append_mean_us=7527 journal_append_p50_us=10000 journal_append_p95_us=10000 journal_append_p99_us=50000 commands=20300 command_mean_us=7533 command_p50_us=10000 command_p95_us=10000 command_p99_us=50000 queue_depth_max=0 checkpoints_during_load=0
bench many_worlds unit=ms_per_command median=8.549 min=4.727 reps=1 p50_ms=8.549 p95_ms=11.029 p99_ms=11.904 wake_p50_ms=1.003 wake_p95_ms=1.690 wake_p99_ms=1.797 input_ack_p50_ms=7.722 input_ack_p95_ms=9.982 input_ack_p99_ms=10.840 target_p99_ms=50 target_met=true idle_worlds=1000 active_worlds=100 events_per_second=20 duration_secs=10 commands=20000 load_elapsed_secs=10.010 completed_events_per_second=1998.0 checkpoint_triggers=100 checkpoints=100 evicted=100 reopened=100 max_open_worlds=256 max_sessions=1024
```

Both reference-laptop runs meet the p99 target: 11.601 ms and 11.904 ms
against 50 ms. Each completed all 20,000 scheduled inputs and passed the
checkpoint, eviction, and reopen assertions for all 100 active worlds.
This is the reference-machine confirmation requested after the 2026-11-30
fleet-runner result; #557's latency criterion is now met on the reference
laptop.

## F12.10 fair-scheduler recheck (2026-12-03)

Machine class: reference laptop `amd` — AMD Ryzen 7 7840U (16 logical
CPUs), NixOS 26.11, Linux 6.18.60, rustc/cargo 1.99.1. The clean checkout
was current `origin/main` at `c7ca26fd933f8b8fc552a733f94e606bc333ec11`.
Before the first measured run, load averages were 1.14 / 3.16 / 3.79;
there was no compiler running. The lane ran outside `opencode.service` and
`openchamber.service`.

The benchmark was built from `pkgs/id` under `fleet shell --target local
--build` (the host's `fleet-build-lock`), then each workload was run five
times under the same lock with a distinct home-volume `TMPDIR`:

```sh
rustup run 1.99.1 cargo bench --manifest-path Cargo.toml \
  --bench world_bench --no-run
TMPDIR=/home/user/bench15577-<unique> ~/tools/fleet-build-lock \
  /home/user/build-cache/broker-pool/id-test-rf38f621c.2/release/deps/world_bench-7042176386624f48 \
  --only fuel_spin_isolation
TMPDIR=/home/user/bench15577-<unique> ~/tools/fleet-build-lock \
  /home/user/build-cache/broker-pool/id-test-rf38f621c.2/release/deps/world_bench-7042176386624f48 \
  --only fuel_spin_persistent
```

Each run paired 300 calm and 300 spinning victim samples at 100 offered
commands/s with 15 spinner worlds and 20,000,000 fuel per spin. All ten
runs completed all 300 spinning-phase samples. The median delivered victim
throughput was 96.34 commands/s (range 96.28–96.43) for isolation and
96.93 commands/s (range 96.90–96.93) for persistent spinning.

Fleet verification used `cargo +1.99.1 test --manifest-path
pkgs/id/Cargo.toml -p id-worlds --lib guest_burn`: [run 47112941143](https://github.com/dezren39/fleet/actions/runs/47112941143)
passed 13, failed 0, ignored 0 (1,449 filtered out).

| Workload               | Calm victim p99, ms (median; range) | Spinning victim p99, ms (median; range) | p99 ratio (median; range) | Runs at or below 1.10x |
| ---------------------- | ----------------------------------: | --------------------------------------: | ------------------------: | ---------------------: |
| `fuel_spin_isolation`  |                 2.219 (1.494–2.413) |                    7.616 (6.188–12.217) |       3.432 (2.667–8.175) |                    0/5 |
| `fuel_spin_persistent` |                 2.376 (1.856–2.944) |                     3.142 (2.225–3.580) |       1.067 (0.915–1.929) |                    3/5 |

Per-run latency and completed throughput (300 spinning samples in every
run):

| Workload               | Run | Calm p99, ms | Spinning p99, ms | Ratio | Commands/s |
| ---------------------- | --: | -----------: | ---------------: | ----: | ---------: |
| `fuel_spin_isolation`  |   1 |        2.092 |           10.494 | 5.017 |      96.28 |
| `fuel_spin_isolation`  |   2 |        1.494 |           12.217 | 8.175 |      96.34 |
| `fuel_spin_isolation`  |   3 |        2.219 |            7.616 | 3.432 |      96.37 |
| `fuel_spin_isolation`  |   4 |        2.320 |            6.188 | 2.667 |      96.34 |
| `fuel_spin_isolation`  |   5 |        2.413 |            7.178 | 2.975 |      96.43 |
| `fuel_spin_persistent` |   1 |        2.376 |            2.225 | 0.936 |      96.93 |
| `fuel_spin_persistent` |   2 |        1.856 |            3.580 | 1.929 |      96.93 |
| `fuel_spin_persistent` |   3 |        2.069 |            3.276 | 1.584 |      96.90 |
| `fuel_spin_persistent` |   4 |        2.582 |            2.362 | 0.915 |      96.93 |
| `fuel_spin_persistent` |   5 |        2.944 |            3.142 | 1.067 |      96.90 |

The isolation result remains above the F12.10 1.10x target in all five
repetitions. Its profile attributes most of the added tail to victim input
acknowledgement (median p99 5.981 ms spinning vs 0.267 ms calm); wake
lateness also rose (4.187 ms vs 2.076 ms). Journal appends were zero and
the victim queue depth stayed zero. Persistent spinning met 1.10x in three
of five repetitions, but its 1.929x worst run means the median alone does
not establish a stable pass. These are repeatable reference-host bounds
for the current scheduler and workload, not a claim that the hardware is
the sole limit; the F12.10 isolation target remains unmet.

### 1 ms quantum experiment (2026-12-03)

This was a controlled candidate on the same reference laptop, before
changing the wake mechanism: `GUEST_QUANTUM` was reduced from 2 ms to
1 ms. The binary was built remotely from `fa719d8c2e452e47236b75a68093d8bed818d256`
by Fleet run [47122877726](https://github.com/dezren39/fleet/actions/runs/47122877726);
the focused `guest_burn` suite passed 13/13. The binary artifact was run
on AMD Ryzen 7 7840U, 16 logical CPUs, with pre-run load averages
1.24 / 1.11 / 1.29. The lane ran outside `opencode.service` and
`openchamber.service`, and no compiler was running during measurement.

Each workload was run five times with the same command shape, changing
only the workload name and a unique home-volume `TMPDIR` per run:

```sh
TMPDIR=/home/user/bench27221-1ms-isolation-<run> \
  /tmp/agent-next-24-local-27221-artifact/fleet-output/world_bench \
  --only fuel_spin_isolation
TMPDIR=/home/user/bench27221-1ms-persistent-<run> \
  /tmp/agent-next-24-local-27221-artifact/fleet-output/world_bench \
  --only fuel_spin_persistent
```

Each run collected all 300 calm and 300 spinning samples. Throughput below
is 300 acknowledged spinning inputs divided by `spinning_elapsed_secs`.

| Workload               | Calm p99 median, ms (range) | Spinning p99 median, ms (range) | Ratio median (range) | Runs at or below 1.10x | Throughput median (range), commands/s |
| ---------------------- | --------------------------: | ------------------------------: | -------------------: | ---------------------: | ------------------------------------: |
| `fuel_spin_isolation`  |         1.805 (1.404–2.030) |             6.330 (5.201–8.222) |  4.508 (2.562–5.222) |                    0/5 |                   96.40 (96.28–96.56) |
| `fuel_spin_persistent` |         1.713 (1.419–2.177) |             3.180 (2.914–3.866) |  1.853 (1.339–2.526) |                    0/5 |                   96.90 (96.90–96.96) |

Per-run results and profile attribution:

| Workload               | Run | Calm p99, ms | Spinning p99, ms | Ratio | Commands/s | Spinning wake p99, ms | Spinning input-ack p99, ms |
| ---------------------- | --: | -----------: | ---------------: | ----: | ---------: | --------------------: | -------------------------: |
| `fuel_spin_isolation`  |   1 |        1.819 |            6.213 | 3.416 |      96.56 |                 4.183 |                      4.364 |
| `fuel_spin_isolation`  |   2 |        1.498 |            7.822 | 5.222 |      96.40 |                 3.787 |                      4.860 |
| `fuel_spin_isolation`  |   3 |        1.404 |            6.330 | 4.508 |      96.40 |                 3.052 |                      5.174 |
| `fuel_spin_isolation`  |   4 |        1.805 |            8.222 | 4.554 |      96.43 |                 5.125 |                      5.541 |
| `fuel_spin_isolation`  |   5 |        2.030 |            5.201 | 2.562 |      96.28 |                 4.199 |                      3.464 |
| `fuel_spin_persistent` |   1 |        2.177 |            2.914 | 1.339 |      96.90 |                 2.613 |                      1.125 |
| `fuel_spin_persistent` |   2 |        2.025 |            3.265 | 1.612 |      96.96 |                 2.408 |                      1.856 |
| `fuel_spin_persistent` |   3 |        1.419 |            3.180 | 2.241 |      96.90 |                 2.462 |                      1.427 |
| `fuel_spin_persistent` |   4 |        1.713 |            3.174 | 1.853 |      96.90 |                 2.614 |                      1.123 |
| `fuel_spin_persistent` |   5 |        1.531 |            3.866 | 2.526 |      96.90 |                 3.501 |                      1.023 |

The 1 ms setting worsened both median ratios against the 2 ms current-main
recheck above: isolation rose from 3.432x to 4.508x, and persistent from
1.067x to 1.853x. Isolation spinning wake and input-ack p99 medians were
4.183 ms and 4.860 ms. The candidate was reverted; the next experiment
keeps the 2 ms quantum and targets the shared-condition-variable wakeup
path instead.

## F12.10 epoch-yield recheck (2026-12-05; slice 2 before-fix)

The current scheduler branch `51237f7f0519ef9e90ef77d2405e7729ee9f19e4`
was built by Fleet personal run [47525058300](https://github.com/dezren39/fleet/actions/runs/47525058300).
The exact-head `guest_burn` suite passed 18 tests; the optimized
`world_bench` binary was exported with SHA-256
`14a04fd9cfce9fb29776b41096f35ae8c7da5b4e992f9fd6ce5ca974df736171`.
The AMD Ryzen 7 7840U reference host was outside `opencode.service` and
`openchamber.service`. The parsed 5-minute load was 2.79 before the
isolation set and 2.69 before the persistent set (gate: <=4). Each
workload ran five times, sequentially, with no quick mode:

```sh
/tmp/agent-next-22-local-27221-run-47525058300/world_bench --only fuel_spin_isolation
/tmp/agent-next-22-local-27221-run-47525058300/world_bench --only fuel_spin_persistent
```

Every run acknowledged all 300 spinning-phase samples. The isolation
result is substantially outside target; persistent spinning also remains
above the median target:

| Workload               | Calm victim p99, ms (median; range) | Spinning victim p99, ms (median; range) | p99 ratio (median; range) | Runs <=1.10x | Throughput, commands/s (median; range) |
| ---------------------- | ----------------------------------: | --------------------------------------: | ------------------------: | -----------: | -------------------------------------: |
| `fuel_spin_isolation`  |                 1.314 (1.192–2.150) |                 62.196 (23.970–481.066) |   47.327 (14.389–403.733) |          0/5 |                    94.10 (82.44–94.43) |
| `fuel_spin_persistent` |                 1.527 (1.451–1.690) |                     1.905 (1.487–2.120) |       1.231 (0.880–1.420) |          1/5 |                    96.93 (96.87–96.96) |

| Workload               | Run | Calm p99, ms | Spinning p99, ms |   Ratio | Commands/s |
| ---------------------- | --: | -----------: | ---------------: | ------: | ---------: |
| `fuel_spin_isolation`  |   1 |        1.255 |           92.376 |  73.593 |      94.43 |
| `fuel_spin_isolation`  |   2 |        1.314 |           62.196 |  47.327 |      93.63 |
| `fuel_spin_isolation`  |   3 |        1.192 |          481.066 | 403.733 |      82.44 |
| `fuel_spin_isolation`  |   4 |        2.150 |           30.938 |  14.389 |      94.10 |
| `fuel_spin_isolation`  |   5 |        1.597 |           23.970 |  15.005 |      94.13 |
| `fuel_spin_persistent` |   1 |        1.527 |            2.008 |   1.315 |      96.93 |
| `fuel_spin_persistent` |   2 |        1.493 |            2.120 |   1.420 |      96.87 |
| `fuel_spin_persistent` |   3 |        1.451 |            1.787 |   1.231 |      96.93 |
| `fuel_spin_persistent` |   4 |        1.690 |            1.487 |   0.880 |      96.96 |
| `fuel_spin_persistent` |   5 |        1.612 |            1.905 |   1.182 |      96.93 |

The paired profiles report isolation spinning wake p99 median 52.196 ms
(13.971–471.068), versus input-ack p99 median 17.070 ms
(14.581–22.223); calm wake/input-ack medians were 1.193/0.221 ms.
There were zero journal appends and `victim_queue_depth_max=0`. The
budget recorded 900 victim waits, but zero spinner yields; the spinner
max turn-fuel delta was 2 despite 35,433–40,472 turn checks. Persistent
spinning recorded zero yields and `spinner_max_turn_fuel_spent=2,320,009`,
below the 3,000,000 short-call classification threshold, so all 15 keys
remained short. Both exit criteria remain unmet. Raw outputs were
`/tmp/agent-next-22-local-27221-isolation-runs-20261205.txt` and
`/tmp/agent-next-22-local-27221-persistent-runs-20261205.txt`.

## F12.10 epoch-yield recheck (2026-12-05; slice 2 candidate)

The candidate at `e4e20fce9773eb5dd6ab32806010d7cab97222d0` was built
and tested by Fleet personal run
[47536207415](https://github.com/dezren39/fleet/actions/runs/47536207415).
The exact-head `guest_burn` suite passed 18 tests, including the runtime
handoff regression. The exported optimized benchmark binary had SHA-256
`72b528c2eda8e14ab984917dda245f879ac6e816a6ab52217d8d548b9c68e792`.
The AMD Ryzen 7 7840U reference host was outside
`opencode.service` and `openchamber.service`; the 5-minute load was 3.17
before the isolation set and 3.44 before the persistent set (gate: <=4).
The default shared guest-burn bound was 2. The full runs used no quick
mode and each acknowledged all 300 spinning-phase victim samples.

Exact invocations:

```sh
/tmp/agent-next-22-local-27221-run-47536207415/world_bench --only fuel_spin_isolation
/tmp/agent-next-22-local-27221-run-47536207415/world_bench --only fuel_spin_persistent
```

| Workload               | Calm victim p99, ms (median; range) | Spinning victim p99, ms (median; range) | p99 ratio (median; range) | Runs <=1.10x | Victim throughput, commands/s (median; range) |  Spinner throughput (median; range) |
| ---------------------- | ----------------------------------: | --------------------------------------: | ------------------------: | -----------: | --------------------------------------------: | ----------------------------------: |
| `fuel_spin_isolation`  |                 1.507 (1.330–3.104) |                     1.946 (1.686–3.646) |       1.463 (0.551–2.722) |          2/5 |                           94.34 (94.25–94.82) |         158.7 spins/s (149.2–169.3) |
| `fuel_spin_persistent` |                 1.293 (1.232–1.707) |                     1.760 (1.310–2.207) |       1.429 (0.784–1.765) |          2/5 |                           96.93 (96.56–96.96) | 8,204.8 updates/s (7,369.3–8,499.4) |

Per-run latency, ratio, and delivered throughput:

| Workload               | Run | Calm p99, ms | Spinning p99, ms | Ratio | Victim commands/s |  Spinner work/s |
| ---------------------- | --: | -----------: | ---------------: | ----: | ----------------: | --------------: |
| `fuel_spin_isolation`  |   1 |        1.507 |            2.274 | 1.509 |             94.28 |     165.3 spins |
| `fuel_spin_isolation`  |   2 |        1.330 |            1.946 | 1.463 |             94.34 |     155.7 spins |
| `fuel_spin_isolation`  |   3 |        1.339 |            3.646 | 2.722 |             94.25 |     149.2 spins |
| `fuel_spin_isolation`  |   4 |        3.104 |            1.710 | 0.551 |             94.82 |     158.7 spins |
| `fuel_spin_isolation`  |   5 |        1.869 |            1.686 | 0.902 |             94.43 |     169.3 spins |
| `fuel_spin_persistent` |   1 |        1.251 |            2.207 | 1.765 |             96.56 | 7,806.6 updates |
| `fuel_spin_persistent` |   2 |        1.232 |            1.760 | 1.429 |             96.93 | 8,337.0 updates |
| `fuel_spin_persistent` |   3 |        1.707 |            1.339 | 0.784 |             96.96 | 8,499.4 updates |
| `fuel_spin_persistent` |   4 |        1.342 |            1.310 | 0.976 |             96.93 | 8,204.8 updates |
| `fuel_spin_persistent` |   5 |        1.293 |            1.975 | 1.528 |             96.93 | 7,369.3 updates |

The default-bound profiles attribute the remaining tail mainly to input
acknowledgement: isolation spinning wake-p99 median was 1.436 ms versus
1.407 ms calm, while input-ack p99 was 0.435 ms versus 0.194 ms. Persistent
spinning wake/input-ack p99 medians were 1.380/0.435 ms versus
1.161/0.201 ms calm. Journal appends and victim queue depth remained zero.
The spinner keys yielded during isolation, but the five-run isolation
median remains above 1.10x; persistent work also exceeded 1.10x in three
runs. The candidate improved the isolation median from the preceding
3.432x recheck to 1.463x, but does not meet either stability requirement.

An exploratory sizing set used the same binary with
`ID_BENCH_GUEST_BURN_CONCURRENCY=4` for five runs of each workload. Its
isolation ratio median/range was 1.139 (0.917–2.618), with 2/5 runs at or
below 1.10x; persistent was 1.069 (0.568–2.196), with 3/5 at or below
1.10x. This raises spinner throughput but does not establish a stable
pass, so it does not justify changing the production default. A cap-1
isolation probe stalled for 68 seconds waiting on a futex and was stopped
without a result. A cap-3 comparison was not run because the host's
5-minute load was 4.97 at its gate check. Raw output for the accepted
default-bound runs is in `/tmp/agent-next-27-local-27221-isolation-20261205.txt`
and `/tmp/agent-next-27-local-27221-persistent-20261205.txt`; cap-4
exploration is in `/tmp/agent-next-27-local-27221-cap4-20261205.txt`.

**Decision:** keep the production bound at 2. The new epoch-yield path
substantially reduces the isolation p99 ratio but still misses the target,
and raising the bound to 4 gives a noisy result with persistent outliers.
The next slice must reduce victim input-ack tail and then pass five
reference-host runs for both workloads at the production default; the
slice-2 acceptance criterion remains open.

An additional bound-5 sizing probe used the same binary. All five
isolation runs passed the host gate (5-minute load 3.45–3.66), but their
ratios were 2.477, 2.167, 1.162, 1.136, and 1.355; median 1.355, range
1.136–2.477, with 0/5 at or below 1.10x. The persistent workload produced
three gated runs (ratios 1.199, 0.937, 0.784; median 0.937, range
0.784–1.199; 2/3 at or below 1.10x) before the next gate check found load
4.07 and stopped the set. This exploratory probe does not support raising
the production bound and is not a five-run persistent result. Raw output:
`/tmp/agent-next-27-local-27221-cap5-20261205.txt`.

## F12.10 current-scheduler recheck (2026-12-08; slice 2 candidate)

The candidate is PR #20227, `fix(id): preserve scheduler oracles and
correct spinner attribution`, head
`1437aa98ef70ad6945def1d06331d4405b8e1214`, merged as
`7365bcfc40ac238c14a5e979d8275ff00043d078` on 2026-12-05T18:26:32Z. The
exact-head `guest_burn` suite passed 19 tests plus 1 runtime handoff
(Fleet personal run
[47553080625](https://github.com/dezren39/fleet/actions/runs/47553080625)).
The optimized benchmark binary was exported by Fleet personal run
[47555403514](https://github.com/dezren39/fleet/actions/runs/47555403514)
(artifact `fleet-output` id 15948302420) with SHA-256
`fd4797aea89e9b660222825ad1d2bf9c2e83af3d36f554c00733dcec8d2017ef`,
independently verified against the run manifest after download. The
AMD Ryzen 7 7840U reference host was outside `opencode.service` and
`openchamber.service` (both inactive; executor cgroup
`laptop-agent.service`); the 5-minute load was 2.43 before the
isolation set and 2.72 before the persistent set (gate: <=4). The
default shared guest-burn bound was 2. The full runs used no quick
mode and each acknowledged all 300 spinning-phase victim samples.

Exact invocations:

```sh
/tmp/27221-artifact-47555403514/world_bench --only fuel_spin_isolation
/tmp/27221-artifact-47555403514/world_bench --only fuel_spin_persistent
```

| Workload               | Calm victim p99, ms (median; range) | Spinning victim p99, ms (median; range) | p99 ratio (median; range) | Runs <=1.10x | Victim throughput, commands/s (median; range) |  Spinner throughput (median; range) |
| ---------------------- | ----------------------------------: | --------------------------------------: | ------------------------: | -----------: | --------------------------------------------: | ----------------------------------: |
| `fuel_spin_isolation`  |                 2.184 (1.237–4.816) |                     1.813 (1.483–2.225) |       0.679 (0.425–1.640) |          3/5 |                           94.46 (94.04–94.70) |         163.1 spins/s (154.2–167.6) |
| `fuel_spin_persistent` |                 1.514 (1.327–2.155) |                    1.627 (1.269–12.727) |       1.012 (0.755–9.593) |          3/5 |                           96.97 (96.68–97.00) | 8,674.3 updates/s (6,481.1–9,547.8) |

Per-run latency, ratio, and delivered throughput:

| Workload               | Run | Calm p99, ms | Spinning p99, ms | Ratio | Victim commands/s |  Spinner work/s |
| ---------------------- | --: | -----------: | ---------------: | ----: | ----------------: | --------------: |
| `fuel_spin_isolation`  |   1 |        1.237 |            1.493 | 1.208 |             94.19 |     161.1 spins |
| `fuel_spin_isolation`  |   2 |        4.816 |            2.046 | 0.425 |             94.52 |     167.6 spins |
| `fuel_spin_isolation`  |   3 |        1.357 |            2.225 | 1.640 |             94.04 |     154.2 spins |
| `fuel_spin_isolation`  |   4 |        2.802 |            1.813 | 0.647 |             94.46 |     163.1 spins |
| `fuel_spin_isolation`  |   5 |        2.184 |            1.483 | 0.679 |             94.70 |     163.8 spins |
| `fuel_spin_persistent` |   1 |        1.528 |            6.832 | 4.472 |             96.84 | 7,413.0 updates |
| `fuel_spin_persistent` |   2 |        1.481 |            1.499 | 1.012 |             96.97 | 9,547.8 updates |
| `fuel_spin_persistent` |   3 |        1.514 |            1.269 | 0.838 |             97.00 | 8,674.3 updates |
| `fuel_spin_persistent` |   4 |        1.327 |           12.727 | 9.593 |             96.68 | 6,481.1 updates |
| `fuel_spin_persistent` |   5 |        2.155 |            1.627 | 0.755 |             96.97 | 8,723.1 updates |

The profiles show the epoch-yield change working: isolation spinners
yielded 1,922–2,187 times per run (median 2,084; the Dec 3 merged-main
runs recorded zero yields) and their max turn-fuel delta was 2, while
the victim's max turn-fuel spent was 4,117–5,141 ms of fuel against
the 2,000-fuel yield threshold (`victim_long_call=true` in all five
runs). Isolation spinning wake/input-ack p99 medians were 1.468/0.432
ms versus 1.235/0.173 ms calm. Persistent spinning wake/input-ack p99
medians were 1.455/0.285 ms versus 1.372/0.197 ms calm, but the
medians hide two severe persistent outliers: runs 1 and 4 recorded
spinning input-ack p99 of 5.107 ms and 11.263 ms (ratios 4.472 and
9.593), while the other three runs stayed at or below 1.012. Journal
appends and victim queue depth remained zero in both sets. Compared
with the Dec 3 merged-main measurement (isolation ratio median 5.580,
persistent 0.984) and the Dec 5 epoch-yield recheck (1.463 / 1.429),
the current scheduler cuts the isolation median to 0.679 while the
persistent median is flat at 1.012. Raw output is in
`/tmp/27221-0936-R-AL-runs.txt` on the reference host.

**Decision:** both medians now meet the 1.10x exit criterion, but
only 3/5 runs in each set do, so the standing bar — five
reference-host runs for both workloads at the production default —
is not met and the slice-2 acceptance criterion remains open. The
next slice must tame the persistent input-ack tail blowouts (runs 1
and 4 above) and account for the isolation calm-phase outlier (run 2:
calm p99 4.816 ms with calm input-ack p99 3.790 ms — a calm-phase
anomaly, not spinner-caused). No production bound change is proposed.

## F12.11 precise-ticker driver (2026-12-08; slice 2 advance)

The slice-2 follow-up changes only how the fuel-spin victim ticks
are driven: a dedicated ticker thread sleeps with
`std::thread::sleep` (nanosleep) and sends absolute deadlines over an
mpsc channel, so the async driver only awaits the channel handoff
instead of a tokio `sleep_until` woken through the epoll timer.
Branch `xaltha/0936-R-CE-15577-precise-driver`, commit `3b8468264`
(the measurement below ran at `4e22aa752`; `3b8468264` adds only the
`--only` registry entry for the new dispatch). The oracles live as
`check_*` fns beside the ticker with thin `#[tokio::test]` wrappers
and a `ticker_selfcheck` bench dispatch, following the
`stress_selfcheck` pattern (`harness = false` never builds with
`--test`).

Measured on a GitHub-hosted runner (fleet-build image, 3 spinner
worlds), Fleet run
[48120154293](https://github.com/dezren39/fleet/actions/runs/48120154293)
— **not** the AMD reference host, so these numbers are not
comparable to the laptop baseline above; they are a same-host
sanity check of the new driver:

| Workload               | Calm victim p99, ms | Spinning victim p99, ms | p99 ratio | Calm wake p99, ms | Spinning wake p99, ms | Calm input-ack p99, ms | Spinning input-ack p99, ms |
| ---------------------- | ------------------: | ----------------------: | --------: | ----------------: | --------------------: | ---------------------: | -------------------------: |
| `fuel_spin_isolation`  |               0.942 |                   1.059 |     1.124 |             0.268 |                 0.108 |                  0.726 |                      0.804 |
| `fuel_spin_persistent` |               0.964 |                   0.769 |     0.797 |             0.408 |                 0.316 |                  0.784 |                      0.588 |

Same run, same host, the `many_worlds` driver — still on tokio
`sleep_until` — recorded wake p50 1.191 ms / p95 1.946 ms / p99
2.048 ms, against the fuel-spin victim's 0.108–0.408 ms wake p99
under the precise ticker. That contrast is consistent with the
diagnosis (the tail is the bench driver's own wake lateness, not
guest scheduling), but it is one run on a different host class, not
acceptance evidence.

Verification of the change itself: `ticker_selfcheck` printed both
oracles ok (Fleet run
[48136855313](https://github.com/dezren39/fleet/actions/runs/48136855313));
`cargo test --lib bench_only_filter` passed 4/4 (Fleet run
[48136942983](https://github.com/dezren39/fleet/actions/runs/48136942983));
scoped `rustfmt --check` on `benches/world_bench.rs` is clean
(`cargo fmt --check` on the whole package still reports pre-existing
drift in untouched files at this base). The release binary for the
new head is cached as Actions cache key
`world-bench-15577-3b8468264-v2` in `dezren39/fleet`
(`nix-store` path
`/nix/store/i10s4p1blq50ca8ds5x5fq0gfczpggh1-world_bench`).

**Decision:** the driver change lands as a slice-2 advance; it does
not close #15577. Slice-2 acceptance — five reference-host runs for
both workloads at the production default — remains open pending the
laptop 5+5 re-measure with the new binary. That re-measure is
blocked on `fleet queue dispatch` placement (all surfaces 422 since
2026-12-08 ~17:10 UTC), which is the only path that uploads a
`fleet-output` artifact retrievable on the laptop; the raw
`fleet-run.yml` fallback has no upload step, and an in-leg artifact
upload is impossible (the leg container receives no
`ACTIONS_RUNTIME_TOKEN`).

## Host ABI & Capability Boundary

The `world_bench` workloads measured here exercise guest modules running across three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../examples/roc-world/ABI.md), [`host.zig`](../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../examples/roc-web-wasm/ABI.md) and [`host.zig`](../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
