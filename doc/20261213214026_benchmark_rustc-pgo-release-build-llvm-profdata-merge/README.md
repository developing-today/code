# rustc Profile-Guided Optimization Benchmark Protocol (llvm-profdata)

Benchmark protocol for deciding, with evidence, whether a hot CLI or
server binary in this repo should ship a profile-guided build. PGO is a
three-stage pipeline — instrument, exercise, optimise — and every
published disappointment with it traces to one of the same causes: the
profile workload did not resemble production, the flags differed between
stages, or the comparison measured noise. This protocol controls all
three.

Filed for developing-today/code#25182 (batch 21513-b124, Track I
follow-up; refs #21513, #18437, #20785). Source supplement:
research-supplement-rustc-profile-guided-optimization-pgo-llvm-profdata-21513-b124-v1.

## 1. Candidate selection

- [ ] The binary is CPU-bound in its own code on a hot path (CLI tools
      dominated by process startup, I/O wait, or a child process gain
      nothing and are recorded as rejected candidates, with the reason).
- [ ] A stable, repeatable workload exists that exercises the hot path
      the way production does. No representative workload, no PGO:
      a profile trained on the test suite optimises the test suite.
- [ ] The baseline is the current release profile, unchanged. Record
      the exact baseline: rustc version, target, full RUSTFLAGS,
      Cargo profile settings, and the commit.

## 2. Stage 1 — instrumented build

```sh
RUSTFLAGS="-C profile-generate=/tmp/pgo-data" cargo build --release
```

- [ ] The `llvm-tools` rustup component is installed for the exact
      toolchain in use (`rustup component add llvm-tools`); the
      `llvm-profdata` binary is taken from that toolchain's
      `lib/rustlib/<target>/bin/`, never from a system LLVM of a
      different version — profile formats are version-sensitive and a
      mismatched merge fails or, worse, silently mis-merges.
- [ ] Only the profile-generate flag differs from baseline. Codegen
      units, LTO, opt-level, target-cpu: identical. Any other delta
      invalidates the comparison and must be benchmarked separately.
- [ ] The instrumented binary is never shipped or benchmarked for the
      headline number; instrumentation overhead (typically 5–20%) is
      expected and is not a result.

## 3. Stage 2 — training workload and merge

- [ ] The workload is the recorded representative workload from §1,
      run long enough that the hot functions dominate the profile
      (check: the merged profile's top functions are the known hot
      path, not startup or error handling).
- [ ] All `.profraw` files are merged into one profile:

```sh
llvm-profdata merge -o /tmp/merged.profdata /tmp/pgo-data
```

- [ ] The merged profile is archived with the run record (hash, size,
      workload description, date). A profile with no provenance is
      not reused for a later release — profiles go stale as code
      changes, and a stale profile can make the binary slower than
      the unprofiled build.
- [ ] Multiple runs and, where relevant, multiple workload variants
      are merged rather than cherry-picked; cherry-picking one lucky
      run is training on noise.

## 4. Stage 3 — optimised build

```sh
RUSTFLAGS="-C profile-use=/tmp/merged.profdata" cargo build --release
```

- [ ] Same rule as stage 1: only the profile-use flag differs from
      baseline.
- [ ] Build warnings about profile mismatches (functions changed since
      training, hash mismatches) are recorded and counted. A build
      that discards most of the profile for staleness is a failed run,
      not a small win.
- [ ] Where BOLT or post-link optimisation is proposed, it is a
      separate experiment after PGO, never stacked into the same
      measurement.

## 5. Measurement methodology

- [ ] Same machine, same inputs, interleaved A/B runs (baseline,
      PGO, baseline, PGO …) to cancel thermal and neighbour drift;
      a fixed run count (≥10 per side) with median and spread
      reported — a single best-of number is not a result.
- [ ] Report wall time and, for servers, throughput at fixed
      concurrency plus p50/p99 latency; report binary size delta.
- [ ] Report the null result honestly: gains under ~2% or inside the
      measured noise band are "no benefit", and the added build
      complexity is then unjustified.
- [ ] Cold-start-sensitive CLIs also report cold-start separately;
      PGO can trade startup for steady-state, and either number alone
      misleads.

## 6. Adopt / reject criteria and maintenance

Adopt for a binary only when all hold: representative workload exists;
median gain on the primary metric exceeds the noise band by a stated
margin; no regression beyond noise on the secondary metrics; and an
owner accepts the ongoing costs below. Otherwise reject, and record
the numbers so the question is not re-litigated without new evidence.

Ongoing costs an adopter signs up for: a two-pass build in CI (build
time roughly doubles for the profiled artefact), a profile-refresh
cadence (re-train on a schedule and on major hot-path changes, with
the stale-profile check from §4 in CI), and a fallback — the release
pipeline must still produce a correct binary when the profile is
missing, never fail the release on it.

## 7. Acceptance checklist for a benchmark run

- [ ] Candidate, baseline identity, and workload recorded (§§1–2).
- [ ] llvm-profdata taken from the building toolchain's llvm-tools.
- [ ] Flags identical across stages except the profile flag.
- [ ] Merged profile archived with provenance and hash.
- [ ] Interleaved A/B results with median, spread, and size delta.
- [ ] Explicit adopt/reject verdict against §6, recorded on the issue.
