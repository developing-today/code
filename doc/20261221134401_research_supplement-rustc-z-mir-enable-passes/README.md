# rustc `-Z mir-enable-passes` Research Supplement

- **Batch**: `21513-b493` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I652-I654`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The Rust Unstable Book -- `mir-enable-passes`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/mir-enable-passes.html)

## 1. Overview & Purpose

The unstable `rustc` compiler flag `-Z mir-enable-passes=<list>` overrides MIR (Mid-level Intermediate Representation) optimization pass enablement on a per-pass basis, bypassing the default pass set selected by `-Z mir-opt-level` and `-C opt-level`. Each entry in the comma-separated list is prefixed with `+` to force-enable a pass or `-` to force-disable it (for example, `-Z mir-enable-passes=+Inline,-SimplifyCfg`).

## 2. Semantics & Override Precedence

- **Comma-separated signed pass names**: `+PassName` enables a pass regardless of the active MIR optimization level; `-PassName` disables a pass even if the current `-Z mir-opt-level` enables it.
- **Unconditional force-enable warning**: As documented in The Rust Unstable Book, forcing a pass on overrides all normal eligibility checks, including guards that keep known-buggy or unsound experimental passes disabled by default.
- **Ordering and deduplication**: Later entries in the flag list or later `-Z mir-enable-passes` arguments on the same `rustc` command line override earlier toggles for the same pass name, allowing layered bisect scripts to start from a baseline level and flip individual passes.
- **Pass naming**: Names match the internal `rustc_mir_transform` pass identifiers (such as `Inline`, `Gvn`, `CopyProp`, `DestProp`, `SimplifyCfg`, `ReferencePropagation`). Unknown pass names trigger a compiler warning or error depending on toolchain version.

## 3. Diagnostic & Bisection Workflows

1. **Miscompilation isolation**: When an optimized build fails tests or exhibits UB suspicion while `-Z mir-opt-level=0` passes, engineers bisect by disabling half the active MIR passes via `-Z mir-enable-passes=-PassA,-PassB,...` until the single offending transformation is isolated.
2. **Pass-level benchmarking**: Pairing `-Z mir-enable-passes=+PassName` with `-Z dump-mir=<filter>` and `-Z time-passes` isolates the compile-time cost and IR delta of a single transformation without changing `-C opt-level` for LLVM.
3. **Regression test minimization**: Rustc UI and codegen tests use `//@ compile-flags: -Z mir-enable-passes=+...` to pin exact MIR transformations independently of default optimization-level changes.

## 4. Operational Risks & Caveats

- **Nightly-only instability**: Pass names, pass order, and soundness invariants change frequently across nightly releases; production builds must never rely on `-Z mir-enable-passes`.
- **Soundness hazard**: Enabling disabled-by-default passes can produce invalid MIR or miscompiled machine code. Always pair exploratory overrides with `-Z validate-mir` when investigating compiler bugs.
- **Cross-crate interaction**: Inlining and cross-crate MIR metadata (`-Z inline-mir`) mean pass toggles on an upstream dependency crate can alter MIR emitted into downstream crates.

## 5. References

- The Rust Unstable Book, `mir-enable-passes`: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/mir-enable-passes.html
