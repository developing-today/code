# FileJournal rewrite RSS probe (#22003)

Run on Linux, once per fresh process:

```sh
set -euo pipefail
cd pkgs/id
cargo build -p id-worlds --example compaction_rss
binary="${CARGO_TARGET_DIR:-target}/debug/examples/compaction_rss"
for old in 2000 100000; do
  for replacement in 64 100000; do
    "$binary" "$old" "$replacement"
  done
done
```

The command takes exactly two integers (1–1,000,000): old committed-entry
count and replacement committed-entry count, excluding the Created header.
Each chat entry has a fixed 256-byte payload. The output is one JSON row.
Use Fleet dispatch for builds and execution; do not build in a sandbox.

## What is measured

The generator streams the old JSONL fixture to disk. The worker opens it
through the real `FileJournal`, retains the recovered entries and constructs
the replacement. It then resets Linux's peak counter with
`/proc/self/clear_refs = 5`, reads baseline VmRSS and reset VmHWM, times only
`WorldJournal::compact`, and reads VmRSS/VmHWM immediately afterward.
Unsupported peak reset fails rather than silently reporting lifetime peak.

`additional_peak_bytes = max(0, peak_rss_bytes - baseline_rss_bytes)` is
**incremental process residency during rewrite**, not total allocated bytes
or total journal/world memory. Setup and replacement inputs remain live,
preventing reuse of those allocations, but previously freed allocator capacity
can still mask new allocations. A small RSS delta does not prove bounded
allocation. Absolute baseline and peak, serialized old/replacement byte counts,
elapsed microseconds, PID, and the replacement digest are also reported.
Linux RSS accounting is approximate; small differences are not meaningful.

The oracle is a matching canonical JSONL BLAKE3 digest followed by reopened
`JournalEntry` equality, both checked **after** the peak sample. This proves
rewrite/reopen preservation for the generated fixture, not world semantic
replay, concurrent safety, power-loss durability, or a production latency tail.
A fresh process per sample plus the peak reset excludes fixture high-water
marks. Repeat samples and retain run identity and machine class before making
comparisons.

## Why vary both axes

The old stress benchmark includes open + restore + replacement in its timed
region and subtracts current RSS from process-lifetime VmHWM. Its historical
~89 MiB at 100k entries cannot alone be attributed to compaction. See
`book/research/research-measurement.md` (compaction path memory row).
The current `compact` serializes the **replacement**, not the old journal,
into one Vec. A large old journal replaced by 64 entries is therefore a
control; a large replacement exposes the actual rewrite buffer. This probe
does not claim to fix recovery's O(n) memory or meet the issue's end-to-end
<16 MiB target.

## Slice acceptance

After this slice, the command above emits isolated rewrite RSS observations
and validates each replacement against a BLAKE3 byte-integrity oracle and
exact reopened value equality. No product behavior
changes, so no product red/green result is claimed. The next implementation
slice should run the same probe before/after bounded streaming serialization,
plus the existing compaction failure/atomicity tests. Full issue completion
still needs shared post-fdatasync group commit, crash trials, and end-to-end
2k/100k/1M checkpoint memory and replay-hash evidence.

## Execution record (2026-12-11)

- Source `21236969dc7a`: Fleet run
  <https://github.com/dezren39/fleet/actions/runs/48815288054>, GitHub Actions
  `ubuntu-24.04`, runner `GitHub Actions 1000033261`, Rust 1.99.1.
  The example compiled successfully (`dev` profile, 2m43s). Execution then
  failed because the submitted command assumed `target/debug` despite Fleet's
  shared `CARGO_TARGET_DIR`. **No RSS number was produced.** This is not a
  product red failure or a numerical baseline. The command above honors the
  target-directory override.
- Corrected follow-up handle `fp_c7d586328eb4f736c3c5370b3bdde62f` remained
  coordinator-queued despite live reported capacity; it was not polled or
  promoted after replacement submission. `fleet queue session --help` lists
  inspect/status/result/list, no safe cancellation command. Do not report it as
  a run; if it is later promoted, it duplicates the replacement run and must
  not overwrite its evidence.
- Replacement uses documented `FLEET_PLACE_COORD=off` escape hatch (to avoid
  the stuck queued claim), portable run
  <https://github.com/dezren39/fleet/actions/runs/48819696003>, handle
  `fp_e186142eda91282a84fbea8b79eda89e`. The run completed successfully at 2026-12-11T16:34Z. The Actions raw
  command log contains all four JSON observations (the reusable `fleet-output`
  artifact upload was skipped; do not claim that artifact was retrieved).
  Source SHA was `794147784bef25d43be328a3538f3b3af4afb1bc`, ref
  `oc-code-03/22003-compaction`; Actions log reports Ubuntu 26.04 runner
  image and Rust 1.99.1. The command attempted to record kernel/CPU in a local
  output file, but those fields were not published or recoverable; exact
  runner hardware/kernel provenance is therefore unavailable. This is a probe
  baseline on that runner class, not the reference laptop.

| Old entries | Replacement entries |  Old bytes | Replacement bytes |      Additional peak RSS | Rewrite time |
| ----------: | ------------------: | ---------: | ----------------: | -----------------------: | -----------: |
|       2,000 |                  64 |    710,953 |            22,707 |        24,576 B (24 KiB) |    55,193 µs |
|       2,000 |             100,000 |    710,953 |        35,688,955 | 35,684,352 B (34.05 MiB) | 1,125,169 µs |
|     100,000 |                  64 | 35,688,955 |            22,707 |        24,576 B (24 KiB) |     7,836 µs |
|     100,000 |             100,000 | 35,688,955 |        35,688,955 | 35,635,200 B (33.98 MiB) |   845,888 µs |

These four one-process-per-cell samples show near replacement-size scaling in
incremental RSS; they do not establish O(1) memory. The high baseline RSS for
large old journals reflects retained recovered entries and is not subtracted
from the reported incremental peak. All four report successful canonical-byte
digest and reopened-entry equality oracles. Raw rows are in run
`48819696003`'s Actions command log at the link above.

- Independent static review agreed with the harness and metric boundaries;
  local `rustfmt` and `git diff --check` passed. No local build/tests ran.
