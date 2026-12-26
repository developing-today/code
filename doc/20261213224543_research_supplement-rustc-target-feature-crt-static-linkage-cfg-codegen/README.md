# Research Supplement: `rustc` -- `#[target_feature]`, `#[cfg(target_feature)]` & `crt-static` Linkage

- **Batch**: `21513-b130` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I169`-`I171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes `rustc` per-function `#[target_feature]` code generation, `#[cfg(target_feature = "...")]` conditional compilation, and `crt-static` C runtime linkage controls from [The Rust Reference: Code Generation Attributes](https://doc.rust-lang.org/reference/attributes/codegen.html), [The Rust Reference: Linkage](https://doc.rust-lang.org/reference/linkage.html), and [The Rust Reference: Conditional Compilation](https://doc.rust-lang.org/reference/conditional-compilation.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Per-Function `#[target_feature]` & `#[cfg(target_feature)]`

- **Function-Level ISA Codegen**: `#[target_feature(enable = "feat1,feat2")]` uses `MetaListNameValueStr` syntax with a single `enable` key containing comma-separated architecture feature names (e.g., `"avx2"`, `"sse4.1"`, `"rdrand"`), instructing the backend to emit instructions using those features for that function.
- **Compile-Time Feature Detection**: `#[cfg(target_feature = "...")]` is set for each platform feature enabled globally for the current compilation target (for instance via `-C target-feature=+avx2` or target defaults). It evaluates compile-time availability only, whereas dynamic CPU dispatch requires runtime detection paired with `#[target_feature]` functions.

### 2.2 Static vs Dynamic C Runtime Linkage (`crt-static`)

- **Target Defaults**: Most Rust targets link the C runtime dynamically by default, whereas `musl` targets (such as `x86_64-unknown-linux-musl`, `i686-unknown-linux-musl`, and `arm*-unknown-linux-musleabi*`) default to **static** C runtime linkage.
- **CLI Override & `cfg` Visibility**: Switching linkage uses `-C target-feature=+crt-static` (static) or `-C target-feature=-crt-static` (dynamic) on targets that support both modes (such as `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-musl`). Targets that do not support switching silently ignore the flag, so binaries must be inspected post-link. Crates and C build scripts detect the active mode via `#[cfg(target_feature = "crt-static")]` (for example, choosing `/MT` vs `/MD` on MSVC).

## 3. Architecture & Operational Guardrails

| Hazard                                                                                         | Root Cause                                                                                                                         | Guardrail                                                                                                              |
| ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `SIGILL` crashes on older CPUs                                                                 | Enabling ISA extensions globally via `-C target-feature=+avx2` or calling `#[target_feature]` functions without runtime CPU checks | Guard `#[target_feature]` calls with runtime feature detection (e.g., `is_x86_feature_detected!`) and scalar fallbacks |
| MSVC CRT mismatch linker errors (`/MT` vs `/MD`)                                               | Compiling bundled C/C++ dependencies with default dynamic CRT while Rust links `+crt-static`                                       | Propagate `#[cfg(target_feature = "crt-static")]` / `CARGO_CFG_TARGET_FEATURE` into `build.rs` C/C++ compiler flags    |
| Assuming `-C target-feature=+crt-static` produced a fully static binary on unsupported targets | Targets without static CRT support silently ignore `+crt-static`                                                                   | Verify linked shared libraries in CI (`ldd` / `readelf -d` / `dumpbin /dependents`)                                    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Code Generation Attributes -- The Rust Reference](https://doc.rust-lang.org/reference/attributes/codegen.html)
- [Linkage (`crt-static`) -- The Rust Reference](https://doc.rust-lang.org/reference/linkage.html)
- [Conditional Compilation (`target_feature`) -- The Rust Reference](https://doc.rust-lang.org/reference/conditional-compilation.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | `SIGILL` crashes on older CPUs | Enabling ISA extensions globally via `-C target-feature=+avx2` or calling `#[target_feature]` functions without runtime CPU checks | Guard `#[target_feature]` calls with runtime feature detection (e.g., `is_x86_feature_detected!`) and scalar fallbacks |
  | MSVC CRT mismatch linker errors (`/MT` vs `/MD`) | Compiling bundled C/C++ dependencies with default dynamic CRT while Rust links `+crt-static` | Propagate `#[cfg(target_feature = "crt-static")]` / `CARGO_CFG_TARGET_FEATURE` into `build.rs` C/C++ compiler flags |
  | Assuming `-C target-feature=+crt-static` produced a fully static binary on unsupported targets | Targets without static CRT support silently ignore `+crt-static` | Verify linked shared libraries in CI (`ldd` / `readelf -d` / `dumpbin /dependents`) |
