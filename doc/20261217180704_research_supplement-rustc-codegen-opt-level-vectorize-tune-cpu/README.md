# rustc Codegen Options: -C opt-level, -C no-vectorize-loops, -C no-vectorize-slp, and -C tune-cpu

- **Batch**: `21513-b310` (`Track I`, cells `I409`-`I411`)
- **Primary Source**: https://doc.rust-lang.org/rustc/codegen-options/index.html
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Optimization Levels (`-C opt-level=val`)

The `-C opt-level` codegen flag controls the LLVM and MIR optimization pipeline applied by `rustc`:

- **`0`**: No optimizations. Unless explicitly overridden via `-C debug-assertions=no`, setting `opt-level=0` automatically enables `cfg(debug_assertions)` (and corresponding runtime overflow checks).
- **`1`**: Basic optimizations that keep compile times fast while removing obvious overhead.
- **`2`**: Moderate optimizations suitable for standard release builds.
- **`3`**: All optimizations, prioritizing execution speed over compile time and binary size.
- **`s`**: Optimizes for smaller binary size.
- **`z`**: Optimizes aggressively for binary size and additionally disables LLVM loop vectorization.

## 2. Disabling LLVM Auto-Vectorization

Two fine-grained codegen flags allow disabling specific LLVM vectorization passes independently of `opt-level`:

- **`-C no-vectorize-loops`**: Disables LLVM loop vectorization (turning off SIMD widening of scalar loop iterations). Useful when diagnosing compiler miscompilations, avoiding code-size bloat on tight loops, or stabilizing performance on workloads where vectorized epilogues regress latency.
- **`-C no-vectorize-slp`**: Disables LLVM superword-level parallelism (SLP) vectorization, which otherwise combines isomorphic independent scalar operations within straight-line basic blocks into vector instructions.

## 3. Microarchitecture Scheduling (`-C tune-cpu=val`)

The `-C tune-cpu` flag instructs `rustc` and LLVM to optimize instruction scheduling, pipeline modeling, and microarchitectural heuristics for a specific target CPU model **without** emitting instructions that are unavailable on the baseline ISA selected by `-C target-cpu`.

- **Portability vs. Throughput**: Unlike `-C target-cpu=native`, which can emit newer SIMD/ISA extensions that trigger `SIGILL` on older CPUs, `-C tune-cpu=<model>` preserves binary compatibility with the baseline `-C target-cpu` while biasing instruction selection and scheduling toward the named microarchitecture.

## 4. Operational Invariants for Spec-Gen Tooling

- Keep `-C target-cpu` pinned to the lowest common denominator deployment ISA when distributing portable binaries, and layer `-C tune-cpu` for the dominant fleet microarchitecture.
- When benchmarking `-C opt-level=z` against `-C opt-level=s`, account for the implicit loop vectorization disable in `z` (comparable to combining `-C opt-level=s` with `-C no-vectorize-loops`).
- When toggling `-C opt-level=0` in diagnostic harnesses, explicitly pass `-C debug-assertions=yes|no` if assertion parity across optimization tiers is required.
