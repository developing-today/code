# FileJournal rewrite RSS probe (#22003)

Run on Linux, once per fresh process:

```sh
set -euo pipefail
cd pkgs/id
nix develop . --command cargo build --locked -p id-worlds --example compaction_rss
binary="${CARGO_TARGET_DIR:-target}/debug/examples/compaction_rss"
for old in 2000 100000; do
  for replacement in 64 100000; do
    "$binary" "$old" "$replacement"
  done
done
```

The command takes exactly two positional integers (`OLD_ENTRIES
REPLACEMENT_ENTRIES`, each in `1..=1_000_000`): old committed-entry count and
replacement committed-entry count, excluding the `JournalEntry::Created`
header (`world_id = "compaction-rss"`, `JOURNAL_VERSION`). Each committed
entry uses `participant_id = 1` and `WorldEventKind::Chat` with a fixed
256-byte `"x"` payload. Running on a non-Linux target fails before touching
files (`cfg!(target_os = "linux")`). The output is one 14-field JSON row on
stdout (`metric`: `"file_journal_rewrite_rss_v1"`, `pid`, `old_entries`,
`replacement_entries`, `old_bytes`, `replacement_bytes`, `baseline_rss_bytes`,
`reset_peak_bytes`, `after_rss_bytes`, `peak_rss_bytes`,
`additional_peak_bytes`, `elapsed_us`, `replacement_blake3`, and `oracle`:
`"canonical JSONL digest and reopened JournalEntry equality"`).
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
Before [#23911](https://github.com/developing-today/code/pull/23911), `compact`
encoded the whole **replacement** into one Vec. Replacing a large journal
with 64 entries was the control; a large replacement exposed the old buffer.
The implementation now streams JSONL through a 64 KiB buffer and flushes
before syncing the replacement. This bounds the staging buffer, not the
caller-owned entries or recovery's memory. The same four cells let us
compare the rewrite across both sizes without treating it as an end-to-end
memory budget.

## What remains to verify

The probe checks a matching canonical replacement digest and exact entries
after reopening. It does not emulate crashes, measure end-to-end restoration
memory, or demonstrate shared post-fdatasync group commit. Retain these
separate acceptance checks and gather repeated samples before using the
elapsed times as latency estimates.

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

## Fixed-buffer execution record (2026-12-12)

[Exact refreshed-head Fleet run](https://github.com/dezren39/fleet/actions/runs/48980174698/job/150650959701)
tested `b3468e606ce834ec1a89c4b892ee3d7fc6cb3a47` with 18 focused journal
tests and four Linux rewrite samples. Each cell passed the digest and
reopen oracles. The 22,707-byte and 35,688,955-byte replacement encodings
matched the corresponding sizes in the first run.

| Old entries | Replacement entries | Before additional peak (B) | After additional peak (B) | After absolute peak (B) | After rewrite time (µs) |
| ----------: | ------------------: | -------------------------: | ------------------------: | ----------------------: | ----------------------: |
|       2,000 |                  64 |                     24,576 |                    24,576 |               8,704,000 |                  98,730 |
|       2,000 |             100,000 |                 35,684,352 |                    65,536 |             110,247,936 |                 769,515 |
|     100,000 |                  64 |                     24,576 |                    73,728 |             108,290,048 |                   4,666 |
|     100,000 |             100,000 |                 35,635,200 |                    65,536 |             209,956,864 |                 778,988 |

The 100,000-entry replacements added about 34 MiB in the earlier run
and 64 KiB in the refreshed run. The largest absolute peak was still
about 200 MiB, because the probe retained the original and replacement
inputs. These are single-process results from different hosted runners,
not a hardware-matched benchmark, proof of bounded whole-process residency,
or an estimate of production latency. See [#22003](https://github.com/developing-today/code/issues/22003)
for recovery, crash and group-commit follow-up.

## Host ABI & Capability Boundary

The `FileJournal` worlds profiled by this compaction probe host guest modules targeting three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../../examples/roc-world/ABI.md), [`host.zig`](../../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../../examples/roc-world/ABI.md#capability-protocol).
