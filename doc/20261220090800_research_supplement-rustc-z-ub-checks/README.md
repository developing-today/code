# Research Supplement: `rustc` `-Z ub-checks` and `core::intrinsics::ub_checks`

- **Batch**: `21513-b436` (`code-producer-seat`)
- **Track / Cells**: Track I (`I577-I579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/std/intrinsics/fn.ub_checks.html
  - https://doc.rust-lang.org/src/core/ub_checks.rs.html

## 1. Purpose and Scope

In `rustc` and `core`, the `ub_checks` mechanism (controlled via `-C debug-assertions` by default or explicitly overridden with `-Z ub-checks=yes|no`) enables runtime precondition checks inside `unsafe` standard-library operations (such as pointer alignment/non-null checks, slice splitting bounds, and `unchecked_*` arithmetic) via `core::ub_checks::assert_unsafe_precondition!`.

## 2. Why `intrinsics::ub_checks()` Differs from `cfg!(ub_checks)`

Per `std::intrinsics::ub_checks` (`pub const fn ub_checks() -> bool`):

- **Downstream Crate Control**: Evaluating `cfg!(ub_checks)` inside precompiled `core`/`std` would freeze the check state to however `std` itself was compiled. By lowering `core::intrinsics::ub_checks()` during codegen of the **caller's** crate, assertions are enabled whenever the downstream user crate has UB checks enabled, and completely optimized out when the user crate disables them.
- **Consteval Determinism**: During compile-time constant evaluation (`consteval`), `intrinsics::ub_checks()` always returns `true` so constant evaluation cannot produce divergent results across crates compiled with different `ub_checks` settings.
- **Miri Interaction**: In `core/ub_checks.rs`, `check_language_ub` explicitly disables language-UB runtime checks under `cfg!(miri)` so Miri can report precise Undefined Behavior diagnostics directly rather than hitting a library panic first.

## 3. Operational and Engineering Notes

- **Testing & Fuzzing**: Enabling `-Z ub-checks=yes` on release-optimized builds (`--release`) allows fuzzers and integration suites to catch `unsafe` standard-library precondition violations at near-release speed without turning on all general `debug_assert!` checks.
- **Not a Security Boundary**: Precondition checks are diagnostic aids (best-effort traps before UB), not a complete sanitizer; combine with Miri and Sanitizers for full soundness verification.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm Rust documentation URLs resolve and verify `intrinsics::ub_checks` and `core/ub_checks.rs` behavior.
