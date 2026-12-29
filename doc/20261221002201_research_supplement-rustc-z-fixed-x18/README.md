# Research Supplement: `rustc -Z fixed-x18` -- AArch64 `x18` Platform Register Reservation

- **Batch / Track / Cells**: `21513-b466` / Track I (Rust Compiler Unstable Flags) / `I616-I618`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _The Rust Unstable Book_, Compiler Flags: `fixed-x18`.
  - Unstable Book entry: <https://doc.rust-lang.org/beta/unstable-book/compiler-flags/fixed-x18.html>

## 1. Purpose and Target Scope

The unstable compiler flag `-Z fixed-x18` instructs `rustc` (and its LLVM backend) to **never allocate or clobber the `x18` general-purpose register** during code generation.

- **Supported architecture**: `aarch64` only.
- **ABI rationale**: Under the ARM64 Procedure Call Standard (AAPCS64), register `x18` is designated as the **platform register**. Operating systems, kernels, and hypervisors may reserve `x18` for platform-specific state (for example, per-CPU data pointers, ShadowCallStack pointers on Android/Linux kernels, or thread-environment blocks on Windows/Darwin). On targets where the default target specification permits general-purpose use of `x18`, `-Z fixed-x18` overrides that behavior so Rust code can safely interoperate with platform runtimes or kernel environments that rely on `x18` remaining intact across calls.

## 2. Code-Generation and Interoperability Implications

- **Register pressure trade-off**: Reserving `x18` removes one caller-saved general-purpose register from LLVM's register allocator on `aarch64`, which can marginally increase stack spills in register-heavy inner loops.
- **Crate-graph uniformity**: If a platform runtime or kernel requires `x18` to remain untouched across all executed instructions, `-Z fixed-x18` must be applied consistently across the entire crate graph (including `core`/`alloc` via `-Z build-std`) as well as any linked C/assembly objects (e.g., `-ffixed-x18` in Clang/GCC). Mixing objects compiled with and without `x18` reservation risks silent corruption of platform state.
- **Inline assembly discipline**: Inline `asm!` blocks on `aarch64` targets using `-Z fixed-x18` must likewise avoid clobbering `x18` unless explicitly saving and restoring it in accordance with the platform ABI.

## 3. Specification and Design Takeaways for Spec-Gen

- **Target-triple gating**: Build-spec generators emitting `-Z fixed-x18` must guard it strictly on `target_arch = "aarch64"` and reject it on non-AArch64 targets.
- **Cross-language ABI symmetry**: When generating FFI or kernel build manifests that enable `-Z fixed-x18` in `RUSTFLAGS`, pair it with `-ffixed-x18` in `CFLAGS` and record the invariant in the target's ABI compatibility checklist.

## 4. Verification Checklist (Integrator / Reviewer)

- Verify the Unstable Book primary-source URL resolves cleanly.
- Confirm `aarch64`-only scope and AAPCS64 platform-register rationale against `fixed-x18.html`.
- Confirm additive-only scope under `doc/20261221002201_research_supplement-rustc-z-fixed-x18/README.md`.
