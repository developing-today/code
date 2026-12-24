# Research Supplement: `rustc -Z stack-protector`

- **Batch**: `21513-b427` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I565-I567`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book (`stack-protector`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/stack-protector.html
  - Rust Tracking / Stabilization Discussion (`rust-lang/rust#114903`): https://github.com/rust-lang/rust/issues/114903

## 1. Purpose and CLI Discovery

`-Z stack-protector=<strategy>` is an unstable `rustc` compiler flag that controls the stack smash protection (stack canary) strategy emitted during code generation.

The Unstable Book directs users to inspect the exact supported strategies for their toolchain via:

```sh
rustc --print stack-protector-strategies
```

Typical strategies correspond to LLVM's stack-protector modes (`none`, `basic`, `strong`, `all`), governing which functions receive stack canary instrumentation on entry and verification before return.

## 2. Key Caveat: LLVM IR Heuristics (`rust-lang/rust#114903`)

As documented in `rust-lang/rust#114903`, a primary stabilization concern is that LLVM's heuristics for `-Z stack-protector=basic` and `-Z stack-protector=strong` were designed around C/C++ IR patterns (such as stack-allocated character arrays and address-taken locals) and do not behave sensibly or predictably on LLVM IR emitted by `rustc`.

Consequences for engineering teams evaluating `-Z stack-protector`:

- **Safe Rust vs. `unsafe` / FFI Boundaries**: Safe Rust enforces bounds checks on array/slice accesses, so stack-buffer overwrites primarily arise across `unsafe` Rust code or linked C/C++ FFI code.
- **Heuristic Mismatch**: Relying on `basic` or `strong` in Rust can either over-instrument benign Rust functions (whose lowered IR takes addresses of stack temporaries) or fail to match expectations derived from C/C++ hardening guides.
- **Explicit Policy Choice**: Teams requiring deterministic coverage across a boundary should benchmark `-Z stack-protector=all` against performance budgets, verify emitted canary instructions in disassembly for the target architecture, and track `#114903` before adopting unstable flags in release pipelines.

## 3. Verification Checklist (Integrator)

- Confirm both primary-source URLs above resolve cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
