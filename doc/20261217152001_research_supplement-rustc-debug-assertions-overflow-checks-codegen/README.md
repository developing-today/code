# `rustc` Codegen Options: `-C debug-assertions` and `-C overflow-checks`

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track I (`I400`-`I402`)
- **Primary Source**:
  - The `rustc` Book, _Codegen Options_: https://doc.rust-lang.org/rustc/codegen-options/index.html

## 1. Default Coupling Between `opt-level`, `debug-assertions`, and `overflow-checks`

In `rustc`, runtime assertion and integer-overflow instrumentation are controlled by two boolean codegen flags that cascade from `opt-level` when omitted:

- **`-C debug-assertions[=yes|no]`**: Controls `#[cfg(debug_assertions)]` and standard library `debug_assert!*` macros. If not explicitly specified on the command line, `rustc` enables `debug-assertions` **only when `-C opt-level=0`**, and disables them for any higher optimization level (`1`, `2`, `3`, `s`, `z`).
- **`-C overflow-checks[=yes|no]`**: Controls runtime arithmetic overflow checks (panicking on integer wraparound for standard `+`, `-`, `*`, shift, and unary negation operations instead of two's-complement wrapping). If not explicitly specified, **`overflow-checks` inherits the effective value of `debug-assertions`** -- enabled when `debug-assertions` is enabled, and disabled otherwise.

## 2. Cargo Profile Behavior & Decoupling Patterns

Cargo maps `[profile.<name>]` fields directly to these `rustc` flags:

- **`[profile.dev]`** (`opt-level = 0`): `debug-assertions = true`, `overflow-checks = true`.
- **`[profile.release]`** (`opt-level = 3`): `debug-assertions = false`, `overflow-checks = false`.
- **Hardened release builds**: Security-critical services, parsers, and consensus/ledger binaries frequently set `overflow-checks = true` inside `[profile.release]` (or a custom profile inheriting `release`) while keeping `debug-assertions = false` and `opt-level = 3` (or `"z"`). This catches silent wraparound bugs in production without incurring `debug_assert!` overhead.
- **Test/prod divergence pitfall**: If CI runs tests under `dev` or a `test-release` profile with `overflow-checks = true`, while production builds inherit `[profile.release]` without `overflow-checks = true`, integer wraparound paths behave differently between test (panic) and production (silent wrap).

## 3. Interaction with Explicit Checked/Wrapping Operations & Standard Library

- Explicit `checked_*`, `saturating_*`, `wrapping_*`, and `overflowing_*` methods are unaffected by `-C overflow-checks`; their semantics remain identical across all profiles.
- Prebuilt standard library crates (`core`, `alloc`, `std`) are compiled with the toolchain's own `debug-assertions-std` / `overflow-checks-std` settings; toggling `-C overflow-checks` in a downstream crate affects that crate's own monomorphized/inline MIR `CheckedBinop` checks rather than recompiling prebuilt non-generic `std` internals.

## 4. Verification Checklist for Rust Build Profiles

- Audit `[profile.release]` and custom deployment profiles to verify whether `overflow-checks = true` is explicitly set for security-sensitive or financial/consensus crates.
- Never rely on `debug_assert!` for untrusted-input validation; reserve `debug_assert!` strictly for internal invariants and use `assert!` or `Result` for boundary checks.
- Verify benchmark and fuzzing profiles document their `debug-assertions` and `overflow-checks` settings explicitly so test behavior matches production assumptions.
