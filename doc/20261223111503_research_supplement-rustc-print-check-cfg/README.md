# `rustc --print=check-cfg -Z unstable-options` (`print_check_cfg`)

- **Track**: Track I (`I769-I771`)
- **Batch**: `21513-b581` (`code-producer-seat`)
- **Primary Sources**:
  - The Rust Unstable Book: _`print_check_cfg`_ (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/print-check-cfg.html`)
  - The Rust Unstable Book: _Compiler flags index_ (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags.html`)

## 1. Purpose and Invocation

The unstable `print_check_cfg` compiler option extends `rustc --print` to emit the set of expected `--check-cfg` configuration names and values recognized by the compiler for a given invocation, including the compiler's built-in **well-known `cfg`s** (such as target architecture, OS, endianness, pointer width, and standard conditional compilation flags).

Standard invocation on nightly/unstable toolchains:

```bash
rustc --print=check-cfg -Z unstable-options lib.rs
```

When combined with `--target <triple>` or explicit `--check-cfg` arguments, tooling can inspect the exact expected `cfg` universe used by `rustc` when evaluating `unexpected_cfgs` lint diagnostics.

## 2. Tooling Integration and Stability Caveats

- **Build-System and IDE Discovery**: Build orchestrators, linters, and static analyzers (outside Cargo's built-in awareness) can query `--print=check-cfg` instead of hardcoding `rustc`'s evolving list of well-known `cfg` keys and values across Rust releases.
- **Output Resilience**: The Rust Unstable Book explicitly cautions that users and downstream parsers **should be resilient** when consuming `--print=check-cfg` output, because both the set of well-known `cfg`s and the exact formatting of this unstable print mode may evolve across compiler versions.
- **Unstable Gate**: Requires `-Z unstable-options` on a nightly compiler (or `RUSTC_BOOTSTRAP=1` where permitted by build policy).

## 3. Spec-Gen Invariants and Validation Checklist

- Always pair `--print=check-cfg` with `-Z unstable-options`; invoking `--print=check-cfg` on stable `rustc` without `-Z unstable-options` fails argument parsing.
- Treat the emitted list as target-dependent: pass the exact `--target` flag matching the build under analysis so target-specific well-known `cfg` values are accurately reflected.
- Parse output defensively without assuming fixed line ordering or a static closed list of keys across toolchain upgrades.
