# Hot-world fan-out and journal append by member count (#18847 cliff 1)

- attempted: 2026-12-03, two dispatches
- runs (org-run, GitHub-hosted runner, 4 vCPU):
  - [47185830338](https://github.com/developing-today/code/actions/runs/47185830338)
    (main `23bc76ea5`): the workload as it stood on main, which
    spawned an unjournaled world (every line reported
    `journal_appends=0`)
  - [47193063909](https://github.com/developing-today/code/actions/runs/47193063909)
    (branch head `3baaef855`, PR #19380): the world journaled through
    a `FileJournal`, in each of the three ack modes
- build: `cargo bench` profile (optimized), toolchain 1.99.1
- workload: `hot_world_sustained`. One world, N subscribed members, a
  chat input stream at R inputs/s for D seconds, rotated across
  max(8, R/4) senders so the per-participant chat cap never refuses
  the stream. Each case sets `ID_BENCH_HWS_MEMBERS`,
  `ID_BENCH_HWS_SENDERS`, `ID_BENCH_HWS_INPUTS_PER_SECOND`,
  `ID_BENCH_HWS_DURATION_SECS` and `ID_BENCH_HWS_JOURNAL_ACK_MODE`.
- measured: per-input fan-out (send until every member has received
  the event), and the world's own journal-append histogram
- oracle: every member's event-stream hash equals the acknowledged
  stream's hash (`hash_equal`), and attained equals requested

This is a CI-class host, not the reference laptop. The numbers give the
curve's shape on this host class; they are not latency commitments.

## The curve

Batched journal (the plan's path), run 47193063909. Every case
attained its requested input count with `hash_equal=true` and no
errors.

| Members | Inputs/s | Inputs | Fan-out p50 / p95 / p99 (µs) | Journal appends | Appends/s |
| ------: | -------: | -----: | ---------------------------- | --------------: | --------: |
|      64 |       20 |    600 | 68 / 111 / 557               |             608 |      20.3 |
|      64 |      200 |  2,000 | 23 / 49 / 523                |           2,050 |     198.3 |
|      64 |    1,000 | 10,000 | 17 / 24 / 441                |          10,250 |     967.7 |
|     128 |       20 |    600 | 86 / 133 / 605               |             608 |      20.3 |
|     128 |      200 |  2,000 | 31 / 60 / 541                |           2,050 |     202.2 |
|     128 |    1,000 | 10,000 | 26 / 36 / 405                |          10,250 |     967.0 |
|     256 |       20 |    600 | 109 / 148 / 602              |             608 |      20.3 |
|     256 |      200 |  2,000 | 48 / 79 / 514                |           2,050 |     202.1 |
|     256 |    1,000 | 10,000 | 42 / 54 / 444                |          10,250 |     965.6 |
|   1,024 |    1,000 | 10,000 | 137 / 158 / 525              |          10,250 |     965.2 |
|   4,096 |    1,000 | 10,000 | 577 / 599 / 985              |          10,250 |     968.2 |

Journal appends exceed inputs by the sender count: the capabilities
are issued through the world actor before the stream starts, so each
is journaled too.

The journal-append histogram reports bucket upper bounds. On the
batched path every case had p50 and p95 in the ≤100 µs bucket and p99
in the ≤500 µs or ≤2 ms bucket.

## Ack modes at 256 members

| Ack mode | Inputs/s | Fan-out p50 / p95 / p99 (µs) | Append p50 / p99 bucket (µs) |
| -------- | -------: | ---------------------------- | ---------------------------- |
| sync     |       20 | 694 / 809 / 1,515            | ≤2,000 / ≤2,000              |
| sync     |      200 | 463 / 571 / 1,721            | ≤500 / ≤2,000                |
| sync     |    1,000 | 416 / 483 / 538              | ≤500 / ≤500                  |
| batched  |       20 | 109 / 148 / 602              | ≤100 / ≤2,000                |
| batched  |      200 | 48 / 79 / 514                | ≤100 / ≤500                  |
| batched  |    1,000 | 42 / 54 / 444                | ≤100 / ≤500                  |
| async    |       20 | 103 / 140 / 153              | ≤100 / ≤100                  |
| async    |      200 | 48 / 70 / 91                 | ≤100 / ≤100                  |
| async    |    1,000 | 39 / 45 / 53                 | ≤100 / ≤100                  |

## Unjournaled baseline

Run 47185830338 measured the workload as main had it, with no
journal. Fan-out alone, in µs, p50 / p95 / p99:

| Members | 20/s           | 200/s        | 1,000/s         |
| ------: | -------------- | ------------ | --------------- |
|      64 | 56 / 87 / 103  | 30 / 41 / 51 | 13 / 18 / 33    |
|     128 | 43 / 69 / 84   | 41 / 55 / 64 | 24 / 44 / 46    |
|     256 | 80 / 109 / 127 | 57 / 75 / 83 | 40 / 59 / 71    |
|     512 |                |              | 75 / 84 / 93    |
|   1,024 |                |              | 142 / 152 / 160 |
|   4,096 |                |              | 561 / 575 / 584 |

The same run's 256-member case at 1,100 inputs/s (275 senders) was
refused at setup with `world participant limit reached`: 256 active
capabilities per world is the default limit, and senders count
against it.

## What the curve shows

- **No cliff from 64 to 256 members, or beyond.** Median fan-out grows
  roughly linearly with member count, about 0.14 µs per member per
  input (42 µs at 256, 137 µs at 1,024, 577 µs at 4,096 at
  1,000 inputs/s). Every case completed its requested input count
  with identical member streams.
- **The journal sets the tail, not the member count.** With the
  batched journal, fan-out p99 sits near 0.4 to 0.6 ms at every
  member count up to 1,024, against 0.03 to 0.16 ms unjournaled. The
  async mode removes that tail (p99 53 µs at 256 members and
  1,000/s), and the sync mode moves the median to about 0.4 to
  0.7 ms because every input waits for its own sync.
- **Append throughput falls slightly short of the offered rate.** At
  1,000 inputs/s the world appended about 966 to 968 entries/s in
  every mode and at every member count, so 10,000 inputs took about
  10.6 s instead of 10 s. The pacer schedules each input from the
  previous acknowledgement, so a late acknowledgement delays the rest
  of the stream rather than building a backlog.
- **Lower rates show higher medians.** At 20 inputs/s the median is
  2 to 4 times the 1,000/s median at every size, consistent with
  idle wake-up cost between widely spaced inputs, not with load.
- **The wall is policy.** The one refusal came from the default
  256-participant limit, which the sender rotation counts against.
  The 275-sender case was refused before it measured anything, and
  the 4,096-member cases measure receivers, not active capabilities,
  so this sweep says nothing about the cost above the limit.

## Qualification

- One run per case, 10 to 30 seconds each, on a shared CI-class
  runner. Treat single-digit-percent differences as noise.
- Fan-out is measured to in-process broadcast receivers. Network
  delivery to remote members is not part of this curve.
- The target paces inputs closed-loop (header note in
  `benches/world_bench.rs`), so offered rate never exceeds what the
  world acknowledges. An open-loop overload run is separate work.
