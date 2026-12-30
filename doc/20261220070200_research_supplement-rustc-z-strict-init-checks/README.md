# Research Supplement: `rustc` `-Z strict-init-checks` Compiler Flag

- **Batch**: `21513-b432` (`code-producer-seat`)
- **Track / Cells**: Track I (`I571-I573`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/unstable-book/compiler-flags/strict-init-checks.html
  - https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html

## 1. Purpose and Compiler Status

`-Z strict-init-checks` is an unstable nightly `rustc` option (`strict_init_checks: bool`, default `false`, `[TRACKED]` in `rustc_session::options`). The Rust Unstable Book notes that the flag has no tracking issue and is intended primarily as an internal compiler option rather than a stabilized user-facing flag.

As documented in `rustc -Z help` and `rustc_session/options.rs`, the flag controls whether `std::mem::uninitialized` and `std::mem::zeroed` panic on additional undefined behavior (UB) cases.

## 2. Semantics and Mechanism

- **Default Behavior (`false`)**: `rustc` already performs compile-time/runtime validity checks for `mem::zeroed` and `mem::uninitialized` on types that obviously forbid zeroed or uninitialized bit patterns (for example, references, `NonNull`, uninhabited types, or `bool` under uninit). Historically, some legacy crates relied on `mem::uninitialized` for types such as primitive integers or structs containing integers even though uninitialized integers are UB in the Rust Abstract Machine.
- **Strict Mode (`-Z strict-init-checks=yes`)**: Tightens the compiler's initialization validity checks so that `mem::uninitialized` and `mem::zeroed` trigger runtime panics (or stricter compile-time/MIR evaluation checks) on a broader class of UB types rather than silently permitting unsound legacy patterns.
- **Preferred Replacement**: Modern Rust code should replace both `mem::uninitialized` (deprecated) and unsafe zero-initialization patterns with `std::mem::MaybeUninit<T>`, initializing all fields before calling `assume_init()`.

## 3. Operational and Engineering Notes

- **Diagnostic Auditing**: Passing `-Z strict-init-checks=yes` on nightly CI or test runs helps uncover latent `mem::zeroed` / `mem::uninitialized` soundness bugs in dependencies or FFI wrappers without requiring full Miri execution.
- **Known Edge Cases**: Because strict initialization checks inspect type layouts in the compiler, pathological or huge layouts combined with `-Z strict-init-checks=yes` can increase compile-time memory usage during uninit-check evaluation (e.g., rust-lang/rust ICE reports on oversized types).
- **Stability Boundary**: Because `-Z strict-init-checks` has no stabilization tracking issue, production builds must not depend on it as a permanent safety guarantee; use it as an opt-in nightly audit flag alongside Miri.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm primary source URLs resolve and verify the flag description matches current nightly `rustc -Z help`.
