# id-core instruction-count gate

Issue #23063. `core_icount.rs` runs five fixed CPU workloads, and
`scripts/core_icount.py` counts the instructions each one executes
under Valgrind's cachegrind. Instruction counts barely move between runs
of the same binary (under 0.07% across four runs on a GitHub-hosted
runner, from allocator and hashing noise), so a shared CI runner can
hold them to a 2% tolerance. Wall time on the same runner varies by far
more than that.

| Workload                 | What it measures                                              |
| ------------------------ | ------------------------------------------------------------- |
| `cbor_decode`            | Strict canonical CBOR decode of a 32-row nested map           |
| `cbor_encode`            | Canonical CBOR encode of the same value                       |
| `envelope_decode_verify` | Signed-envelope decode plus Ed25519 and payload digest checks |
| `content_id`             | BLAKE3 content id over a 4 KiB payload                        |
| `graph_query`            | One page of a subject-bound pattern over 1,024 assertions     |

Each workload runs enough iterations to reach several million
instructions (64 to 640). The script subtracts a `noop` run,
which builds the same inputs and runs nothing, so start-up and input
construction do not count.

## Where it runs

The nightly `id bench` workflow
([`.github/workflows/id-bench.yml`](../../../../../.github/workflows/id-bench.yml),
`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `60 min` timeout on the
default benchmark job; tracked in
[`doc/fleet-schedule-registry.md`](../../../../../doc/fleet-schedule-registry.md)
under **Surface 4**) runs `--check` as its last step, so a regression turns
that night's run red without hiding the wall-time report. Dispatch the workflow
by hand to check a commit sooner.

## Running it

From `pkgs/id`, inside `nix develop` on Linux (Valgrind is in the dev
shell there). Dispatch it remotely like any other build or test:

```sh
python3 scripts/core_icount.py --check          # exit 1 on a regression
python3 scripts/core_icount.py --check --json   # machine-readable report
python3 scripts/core_icount.py --write          # rewrite the baseline
```

`--threshold <percent>` changes the tolerance (default 2.0), and
`--binary <path>` reuses a prebuilt `core_icount` binary.

## Re-baselining

The baseline is `core-icount-baseline.json`. Rewrite it with `--write`
when a change makes a workload faster on purpose, or when the toolchain
or a dependency moves. Say which in the commit message. A count that
rose without a reason is the regression the gate exists to catch.

Counts depend on the compiler and dependency versions, so take the
baseline from the same pinned dev shell the check runs in.

## How this fits with the other benchmarks

- **This gate:** nightly (`17 7 * * *` UTC) and `workflow_dispatch` instruction
  counts for single-threaded hot paths (benchmarks no longer run on PRs per #1781).
- **`pkgs/id/benches/world_bench.rs`:** wall-time medians for the world
  stack (fsync, compaction, replay, fan-out), compared with
  `pkgs/id/benches/baseline.txt` on the reference machine. See
  `pkgs/id/benches/BASELINES.md`.
- **Local iteration:** run a workload directly
  (`cargo bench -p id-core --bench core_icount -- graph_query`) or under
  `valgrind --tool=callgrind` to see where its instructions go.
